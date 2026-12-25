//! Importação de produtos a partir do XML de NF-e (modelo nacional 4.00).
//! Faz somente leitura do XML; os produtos, o fornecedor (emitente) e a NF-e são
//! gravados no perfil Empresa ativo.
use super::erp::{
    ensure_business, format_stock_quantity, normalize_access_key, products, STOCK_QUANTITY_SCALE,
};
use super::Database;
use crate::domain::MAX_CENTS;
use quick_xml::events::Event;
use quick_xml::Reader;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use sha2::{Digest, Sha256};

fn storage_error(error: rusqlite::Error) -> String {
    format!("Não foi possível acessar o banco local: {error}")
}

const MAX_XML_BYTES: usize = 20 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 120;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NfeXmlProductItem {
    pub product_id: i64,
    pub code: Option<String>,
    pub barcode: Option<String>,
    pub name: String,
    pub unit: String,
    pub quantity: String,
    pub unit_price: i64,
    pub total: i64,
    pub action: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NfeXmlImportResult {
    pub issuer_name: Option<String>,
    pub issuer_document: Option<String>,
    pub partner_id: Option<i64>,
    pub partner_action: Option<String>,
    pub nfe_id: Option<i64>,
    pub nfe_action: Option<String>,
    pub invoice_number: Option<String>,
    pub series: Option<String>,
    pub access_key: Option<String>,
    pub total: i64,
    pub items: Vec<NfeXmlProductItem>,
    pub created: i64,
    pub updated: i64,
    pub unchanged: i64,
    pub stock_entered: String,
    pub stock_already_imported: bool,
}

#[derive(Clone, Debug, Default)]
struct ParsedItem {
    code: Option<String>,
    barcode: Option<String>,
    name: String,
    unit: Option<String>,
    quantity_raw: Option<String>,
    unit_price_raw: Option<String>,
    total_raw: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct ParsedNfe {
    issuer_name: Option<String>,
    issuer_document: Option<String>,
    invoice_number: Option<String>,
    series: Option<String>,
    access_key: Option<String>,
    issue_date: Option<String>,
    total_raw: Option<String>,
    items: Vec<ParsedItem>,
}

fn local_name(name: &str) -> &str {
    match name.rfind(':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

fn parse_text(event: &quick_xml::events::BytesText<'_>) -> String {
    let raw = event.xml10_content();
    match quick_xml::escape::unescape(&raw) {
        Ok(value) => value.into_owned(),
        Err(_) => raw.into_owned(),
    }
}

fn entity_text(event: &quick_xml::events::BytesRef<'_>) -> String {
    let raw: &str = event;
    match raw {
        "amp" => "&".to_string(),
        "lt" => "<".to_string(),
        "gt" => ">".to_string(),
        "quot" => "\"".to_string(),
        "apos" => "'".to_string(),
        other => {
            if let Some(hex) = other
                .strip_prefix("#x")
                .or_else(|| other.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| format!("&{other};"))
            } else if let Some(dec) = other.strip_prefix('#') {
                dec.parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| format!("&{other};"))
            } else {
                format!("&{other};")
            }
        }
    }
}

fn append_text(
    parsed: &mut ParsedNfe,
    current: &mut Option<ParsedItem>,
    flags: (bool, bool, bool, bool),
    tag: &str,
    text: &str,
) {
    let (in_emit, in_ide, in_prod, in_total) = flags;
    if text.is_empty() {
        return;
    }
    if in_total {
        if tag == "vNF" {
            parsed
                .total_raw
                .get_or_insert_with(String::new)
                .push_str(text);
        }
        return;
    }
    if in_emit {
        match tag {
            "xNome" => parsed
                .issuer_name
                .get_or_insert_with(String::new)
                .push_str(text),
            "CNPJ" | "CPF" => parsed
                .issuer_document
                .get_or_insert_with(String::new)
                .push_str(text),
            _ => {}
        }
    } else if in_ide {
        match tag {
            "nNF" => parsed
                .invoice_number
                .get_or_insert_with(String::new)
                .push_str(text),
            "serie" => parsed.series.get_or_insert_with(String::new).push_str(text),
            "dhEmi" => {
                let buffer = parsed.issue_date.get_or_insert_with(String::new);
                buffer.push_str(text);
            }
            _ => {}
        }
    } else if in_prod {
        if let Some(item) = current.as_mut() {
            match tag {
                "cProd" => item.code.get_or_insert_with(String::new).push_str(text),
                "cEAN" => item.barcode.get_or_insert_with(String::new).push_str(text),
                "xProd" => item.name.push_str(text),
                "uCom" => item.unit.get_or_insert_with(String::new).push_str(text),
                "qCom" => item
                    .quantity_raw
                    .get_or_insert_with(String::new)
                    .push_str(text),
                "vUnCom" => item
                    .unit_price_raw
                    .get_or_insert_with(String::new)
                    .push_str(text),
                "vProd" => item
                    .total_raw
                    .get_or_insert_with(String::new)
                    .push_str(text),
                _ => {}
            }
        }
    }
}

fn parse_nfe(xml: &str) -> Result<ParsedNfe, String> {
    let xml = xml.trim_start_matches('\u{feff}');
    if xml.len() > MAX_XML_BYTES {
        return Err("O XML é muito grande (limite de 20 MB).".into());
    }
    let mut reader = Reader::from_str(xml);
    let mut parsed = ParsedNfe::default();
    let mut stack: Vec<String> = Vec::new();
    let mut in_emit = false;
    let mut in_ide = false;
    let mut in_prod = false;
    let mut in_total = false;
    let mut current: Option<ParsedItem> = None;

    loop {
        match reader.read_event() {
            Err(error) => return Err(format!("XML de NF-e inválido: {error}")),
            Ok(Event::Eof) => break,
            Ok(Event::Start(event)) => {
                let name = local_name(event.name().as_ref()).to_string();
                match name.as_str() {
                    "infNFe" => {
                        for attr in event.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "Id" {
                                let value = attr.value.to_string();
                                if let Some(key) = value.strip_prefix("NFe") {
                                    parsed.access_key = Some(key.trim().to_string());
                                }
                            }
                        }
                    }
                    "emit" => in_emit = true,
                    "ide" => in_ide = true,
                    "det" => current = Some(ParsedItem::default()),
                    "prod" => in_prod = true,
                    "total" => in_total = true,
                    _ => {}
                }
                stack.push(name);
            }
            Ok(Event::Empty(event)) => {
                let qname = event.name();
                let name = local_name(qname.as_ref());
                if name == "infNFe" {
                    for attr in event.attributes().flatten() {
                        if local_name(attr.key.as_ref()) == "Id" {
                            let value = attr.value.to_string();
                            if let Some(key) = value.strip_prefix("NFe") {
                                parsed.access_key = Some(key.trim().to_string());
                            }
                        }
                    }
                }
            }
            Ok(Event::Text(event)) => {
                let text = parse_text(&event);
                let tag = stack.last().map(String::as_str).unwrap_or("");
                append_text(
                    &mut parsed,
                    &mut current,
                    (in_emit, in_ide, in_prod, in_total),
                    tag,
                    &text,
                );
            }
            Ok(Event::GeneralRef(event)) => {
                let text = entity_text(&event);
                let tag = stack.last().map(String::as_str).unwrap_or("");
                append_text(
                    &mut parsed,
                    &mut current,
                    (in_emit, in_ide, in_prod, in_total),
                    tag,
                    &text,
                );
            }
            Ok(Event::End(event)) => {
                let qname = event.name();
                let name = local_name(qname.as_ref());
                match name {
                    "emit" => in_emit = false,
                    "ide" => in_ide = false,
                    "prod" => in_prod = false,
                    "total" => in_total = false,
                    "det" => {
                        if let Some(mut item) = current.take() {
                            if item.barcode.as_deref() == Some("SEM GTIN") {
                                item.barcode = None;
                            }
                            if !item.name.trim().is_empty() {
                                parsed.items.push(item);
                            }
                        }
                    }
                    _ => {}
                }
                stack.pop();
            }
            _ => {}
        }
    }
    if let Some(date) = parsed.issue_date.as_mut() {
        *date = date.trim().chars().take(10).collect();
    }
    for value in [
        &mut parsed.issuer_name,
        &mut parsed.issuer_document,
        &mut parsed.invoice_number,
        &mut parsed.series,
        &mut parsed.total_raw,
    ] {
        if let Some(v) = value.as_mut() {
            *v = v.trim().to_string();
        }
    }
    for item in parsed.items.iter_mut() {
        item.name = item.name.trim().to_string();
        for value in [
            &mut item.code,
            &mut item.barcode,
            &mut item.unit,
            &mut item.quantity_raw,
            &mut item.unit_price_raw,
            &mut item.total_raw,
        ] {
            if let Some(v) = value.as_mut() {
                *v = v.trim().to_string();
            }
        }
    }
    Ok(parsed)
}

/// Converte um decimal textual (ponto ou vírgula decimal) para inteiro escalado por
/// `10^decimals`, com arredondamento half-up. Nunca usa float.
fn parse_decimal_rounded(raw: &str, decimals: usize) -> Result<i64, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(0);
    }
    let negative = raw.starts_with('-');
    let digits = raw.trim_start_matches(['+', '-']);
    let normalized = if digits.contains(',') {
        digits.replace('.', "").replace(',', ".")
    } else {
        digits.to_string()
    };
    let mut parts = normalized.splitn(2, '.');
    let whole = parts.next().unwrap_or("");
    let frac = parts.next().unwrap_or("");
    if (whole.is_empty() && frac.is_empty())
        || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
    {
        return Err(format!("Valor numérico inválido no XML: {raw}"));
    }
    let mut value: i128 = if whole.is_empty() {
        0
    } else {
        whole
            .parse::<i128>()
            .map_err(|_| format!("Valor numérico inválido no XML: {raw}"))?
    };
    for _ in 0..decimals {
        value = value
            .checked_mul(10)
            .ok_or("Valor numérico muito grande no XML.")?;
    }
    let frac_digits: Vec<i128> = frac
        .bytes()
        .map(|b| i128::from(b.saturating_sub(b'0')))
        .collect();
    for (i, digit) in frac_digits.iter().take(decimals).enumerate() {
        let factor = 10i128.pow((decimals - 1 - i) as u32);
        value += digit * factor;
    }
    if frac_digits.get(decimals).copied().unwrap_or(0) >= 5 {
        value += 1;
    }
    if negative {
        value = -value;
    }
    i64::try_from(value).map_err(|_| "Valor numérico muito grande no XML.".to_string())
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

fn digits_only(value: &str) -> String {
    value.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn format_document(raw: &str) -> Option<String> {
    let digits = digits_only(raw);
    match digits.len() {
        14 => Some(format!(
            "{}.{}.{}/{}-{}",
            &digits[0..2],
            &digits[2..5],
            &digits[5..8],
            &digits[8..12],
            &digits[12..14]
        )),
        11 => Some(format!(
            "{}.{}.{}-{}",
            &digits[0..3],
            &digits[3..6],
            &digits[6..9],
            &digits[9..11]
        )),
        _ => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.chars().take(40).collect())
            }
        }
    }
}

fn ensure_issuer_supplier(
    tx: &rusqlite::Transaction<'_>,
    profile_id: i64,
    issuer_name: Option<&str>,
    issuer_document: Option<&str>,
) -> Result<(Option<i64>, Option<String>), String> {
    let Some(raw_name) = issuer_name else {
        return Ok((None, None));
    };
    let name = truncate_chars(raw_name, MAX_NAME_CHARS);
    if name.is_empty() {
        return Ok((None, None));
    }
    let document = issuer_document.and_then(format_document);
    let doc_digits = issuer_document.map(digits_only).unwrap_or_default();

    let mut statement = tx
        .prepare(
            "SELECT id, name, kind, document FROM erp_partners WHERE profile_id=?1 ORDER BY id",
        )
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(storage_error)?;
    let mut existing_partners = Vec::new();
    for row in rows {
        existing_partners.push(row.map_err(storage_error)?);
    }
    drop(statement);

    let lower_name = name.to_lowercase();
    let existing = if !doc_digits.is_empty() {
        existing_partners.iter().find(|(_, _, _, doc)| {
            doc.as_deref().map(digits_only).as_deref() == Some(doc_digits.as_str())
        })
    } else {
        None
    }
    .or_else(|| {
        existing_partners
            .iter()
            .find(|(_, partner_name, _, _)| partner_name.trim().to_lowercase() == lower_name)
    });

    if let Some((id, _, kind, current_doc)) = existing {
        let next_kind = if kind == "customer" {
            "both"
        } else {
            kind.as_str()
        };
        let current_doc_empty = current_doc
            .as_deref()
            .map(digits_only)
            .unwrap_or_default()
            .is_empty();
        let next_doc = if current_doc_empty && document.is_some() {
            document.clone()
        } else {
            current_doc.clone()
        };
        let changed = next_kind != kind || next_doc.as_deref() != current_doc.as_deref();
        if changed {
            tx.execute(
                "UPDATE erp_partners SET kind=?1, document=?2, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?3 AND profile_id=?4",
                params![next_kind, next_doc, id, profile_id],
            )
            .map_err(storage_error)?;
            return Ok((Some(*id), Some("updated".into())));
        }
        return Ok((Some(*id), Some("unchanged".into())));
    }

    tx.execute(
        "INSERT INTO erp_partners(profile_id, name, kind, document) VALUES (?1, ?2, 'supplier', ?3)",
        params![profile_id, name, document],
    )
    .map_err(storage_error)?;
    Ok((Some(tx.last_insert_rowid()), Some("created".into())))
}

fn valid_issue_date(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    if bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && value[0..4].bytes().all(|b| b.is_ascii_digit())
        && value[5..7].bytes().all(|b| b.is_ascii_digit())
        && value[8..10].bytes().all(|b| b.is_ascii_digit())
    {
        Some(value.to_string())
    } else {
        None
    }
}

fn upsert_nfe_record(
    tx: &rusqlite::Transaction<'_>,
    profile_id: i64,
    parsed: &ParsedNfe,
    access_key: Option<&str>,
    partner_id: Option<i64>,
    amount: i64,
) -> Result<(Option<i64>, Option<String>), String> {
    let number = truncate_chars(parsed.invoice_number.as_deref().unwrap_or(""), 30);
    let series = truncate_chars(parsed.series.as_deref().unwrap_or(""), 10);
    let issued_at = parsed.issue_date.as_deref().and_then(valid_issue_date);

    let existing_id: Option<i64> = if let Some(key) = access_key {
        tx.query_row(
            "SELECT id FROM erp_nfe WHERE profile_id=?1 AND access_key=?2",
            params![profile_id, key],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?
    } else if !number.is_empty() {
        tx.query_row(
            "SELECT id FROM erp_nfe WHERE profile_id=?1 AND partner_id IS ?2 AND number=?3 AND series=?4 ORDER BY id LIMIT 1",
            params![profile_id, partner_id, number, series],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?
    } else {
        None
    };

    if let Some(id) = existing_id {
        let current: (
            Option<i64>,
            String,
            String,
            Option<String>,
            String,
            i64,
            Option<String>,
        ) = tx
            .query_row(
                "SELECT partner_id, number, series, access_key, status, amount, issued_at FROM erp_nfe WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .map_err(storage_error)?;
        let (cur_partner, cur_number, cur_series, cur_key, cur_status, cur_amount, cur_issued) =
            current;
        let next_partner = partner_id.or(cur_partner);
        let next_number = if number.is_empty() {
            cur_number.clone()
        } else {
            number
        };
        let next_series = if series.is_empty() {
            cur_series.clone()
        } else {
            series
        };
        let next_key = access_key.map(str::to_string).or(cur_key.clone());
        let next_status = if cur_status == "cancelled" {
            "cancelled".to_string()
        } else {
            "issued".to_string()
        };
        let next_issued = issued_at.or(cur_issued.clone());
        let changed = next_partner != cur_partner
            || next_number != cur_number
            || next_series != cur_series
            || next_key != cur_key
            || next_status != cur_status
            || amount != cur_amount
            || next_issued != cur_issued;
        if changed {
            tx.execute(
                "UPDATE erp_nfe SET partner_id=?1, number=?2, series=?3, access_key=?4, status=?5, amount=?6, issued_at=?7, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?8 AND profile_id=?9",
                params![
                    next_partner,
                    next_number,
                    next_series,
                    next_key,
                    next_status,
                    amount,
                    next_issued,
                    id,
                    profile_id
                ],
            )
            .map_err(storage_error)?;
            return Ok((Some(id), Some("updated".into())));
        }
        return Ok((Some(id), Some("unchanged".into())));
    }

    tx.execute(
        "INSERT INTO erp_nfe(profile_id, partner_id, number, series, access_key, status, amount, issued_at, notes) VALUES (?1, ?2, ?3, ?4, ?5, 'issued', ?6, ?7, 'Importada via XML de NF-e.')",
        params![profile_id, partner_id, number, series, access_key, amount, issued_at],
    )
    .map_err(storage_error)?;
    Ok((Some(tx.last_insert_rowid()), Some("created".into())))
}

fn import_fingerprint(access_key: Option<&str>, xml: &str) -> Result<String, String> {
    if let Some(key) = access_key.filter(|key| !key.is_empty()) {
        if key.chars().count() > 124 {
            return Err("Chave de acesso muito longa no XML de NF-e.".into());
        }
        return Ok(format!("key:{key}"));
    }
    let digest = Sha256::digest(xml.as_bytes());
    Ok(format!("xml:{digest:x}"))
}

impl Database {
    pub fn import_nfe_xml_products(
        &mut self,
        xml: String,
        add_stock: bool,
    ) -> Result<NfeXmlImportResult, String> {
        let profile_id = ensure_business(self)?;
        let mut parsed = parse_nfe(&xml)?;
        parsed.access_key = normalize_access_key(parsed.access_key.as_deref())?;
        if parsed.items.is_empty() {
            return Err("Nenhum produto encontrado no XML de NF-e.".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let fingerprint = import_fingerprint(parsed.access_key.as_deref(), &xml)?;
        let stock_already_imported = add_stock
            && tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_nfe_stock_imports WHERE profile_id=?1 AND fingerprint=?2)",
                    params![profile_id, fingerprint],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(storage_error)?;
        let today: String = tx
            .query_row("SELECT date('now','localtime')", [], |row| row.get(0))
            .map_err(storage_error)?;
        let stock_date = parsed.issue_date.clone().unwrap_or_else(|| today.clone());
        let (partner_id, partner_action) = ensure_issuer_supplier(
            &tx,
            profile_id,
            parsed.issuer_name.as_deref(),
            parsed.issuer_document.as_deref(),
        )?;
        let mut existing = products(&tx, profile_id)?;
        let mut result_items: Vec<NfeXmlProductItem> = Vec::new();
        let mut created = 0i64;
        let mut updated = 0i64;
        let mut unchanged = 0i64;
        let mut stock_entered = 0i64;
        let mut items_total: i128 = 0;

        for item in &parsed.items {
            let name = truncate_chars(&item.name, MAX_NAME_CHARS);
            if name.is_empty() {
                continue;
            }
            let code = item
                .code
                .as_deref()
                .map(|c| truncate_chars(c, 60))
                .filter(|c| !c.is_empty());
            let barcode = item
                .barcode
                .as_deref()
                .map(|c| truncate_chars(c, 60))
                .filter(|c| !c.is_empty());
            let unit = item
                .unit
                .as_deref()
                .map(|u| truncate_chars(u, 12))
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "un".to_string());
            let unit_price =
                parse_decimal_rounded(item.unit_price_raw.as_deref().unwrap_or(""), 2)?
                    .clamp(0, MAX_CENTS);
            let quantity =
                parse_decimal_rounded(item.quantity_raw.as_deref().unwrap_or(""), 4)?.max(0);
            if quantity > 1_000_000_000i64 * STOCK_QUANTITY_SCALE {
                return Err("Quantidade do item excede o limite permitido.".into());
            }
            let total = match item.total_raw.as_deref() {
                Some(raw) if !raw.trim().is_empty() => {
                    parse_decimal_rounded(raw, 2)?.clamp(0, MAX_CENTS)
                }
                _ => {
                    let cents = (i128::from(quantity) * i128::from(unit_price)
                        + i128::from(STOCK_QUANTITY_SCALE / 2))
                        / i128::from(STOCK_QUANTITY_SCALE);
                    cents.clamp(0, i128::from(MAX_CENTS)) as i64
                }
            };

            let mut matched: Option<usize> = None;
            if let Some(code) = &code {
                matched = existing.iter().position(|p| {
                    p.sku
                        .as_deref()
                        .map(|sku| sku.eq_ignore_ascii_case(code))
                        .unwrap_or(false)
                });
            }
            if matched.is_none() {
                let lower = name.to_lowercase();
                matched = existing.iter().position(|p| p.name.to_lowercase() == lower);
            }

            let (product_id, action) = if let Some(index) = matched {
                let product = &mut existing[index];
                let sku = product.sku.clone().or_else(|| code.clone());
                let sale_price = if product.sale_price == 0 && unit_price > 0 {
                    unit_price
                } else {
                    product.sale_price
                };
                let changed = product.sku != sku
                    || product.unit != unit
                    || product.sale_price != sale_price
                    || product.cost_price != unit_price;
                if changed {
                    tx.execute(
                        "UPDATE erp_products SET sku=?1, unit=?2, sale_price=?3, cost_price=?4, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?5 AND profile_id=?6",
                        params![sku, unit, sale_price, unit_price, product.id, profile_id],
                    )
                    .map_err(storage_error)?;
                    product.sku = sku;
                    product.unit = unit.clone();
                    product.sale_price = sale_price;
                    product.cost_price = unit_price;
                    updated += 1;
                    (product.id, "updated")
                } else {
                    unchanged += 1;
                    (product.id, "unchanged")
                }
            } else {
                let sale_price = unit_price;
                tx.execute(
                    "INSERT INTO erp_products(profile_id, name, sku, unit, sale_price, cost_price) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![profile_id, name, code, unit, sale_price, unit_price],
                )
                .map_err(storage_error)?;
                let id = tx.last_insert_rowid();
                existing.push(super::erp::ErpProduct {
                    id,
                    name: name.clone(),
                    sku: code.clone(),
                    unit: unit.clone(),
                    sale_price,
                    cost_price: unit_price,
                    stock_quantity: "0".into(),
                    active: true,
                    created_at: String::new(),
                    updated_at: String::new(),
                });
                created += 1;
                (id, "created")
            };

            if add_stock && !stock_already_imported && quantity > 0 {
                let description = format!(
                    "Importação XML NF-e {}",
                    parsed
                        .invoice_number
                        .as_deref()
                        .filter(|n| !n.is_empty())
                        .or(parsed.access_key.as_deref())
                        .unwrap_or("XML")
                );
                let description = truncate_chars(&description, 200);
                let current: i64 = tx
                    .query_row(
                        "SELECT stock_quantity FROM erp_products WHERE id=?1 AND profile_id=?2",
                        params![product_id, profile_id],
                        |row| row.get(0),
                    )
                    .map_err(storage_error)?;
                let next = current
                    .checked_add(quantity)
                    .filter(|value| *value <= 1_000_000_000i64 * STOCK_QUANTITY_SCALE)
                    .ok_or("Estoque resultante excede o limite.")?;
                tx.execute(
                    "UPDATE erp_products SET stock_quantity = ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                    params![next, product_id, profile_id],
                )
                .map_err(storage_error)?;
                tx.execute(
                    "INSERT INTO erp_stock_movements(profile_id, product_id, kind, quantity, date, description) VALUES (?1, ?2, 'in', ?3, ?4, ?5)",
                    params![profile_id, product_id, quantity, stock_date, description],
                )
                .map_err(storage_error)?;
                stock_entered = stock_entered
                    .checked_add(quantity)
                    .ok_or("Quantidade de estoque importada excede o limite.")?;
            }

            result_items.push(NfeXmlProductItem {
                product_id,
                code,
                barcode,
                name,
                unit,
                quantity: format_stock_quantity(quantity),
                unit_price,
                total,
                action: action.to_string(),
            });
            items_total += i128::from(total);
        }

        if result_items.is_empty() {
            return Err("Nenhum produto encontrado no XML de NF-e.".into());
        }
        let invoice_total = match parsed.total_raw.as_deref() {
            Some(raw) if !raw.trim().is_empty() => {
                parse_decimal_rounded(raw, 2)?.clamp(0, MAX_CENTS)
            }
            _ => items_total.clamp(0, i128::from(MAX_CENTS)) as i64,
        };
        let (nfe_id, nfe_action) = upsert_nfe_record(
            &tx,
            profile_id,
            &parsed,
            parsed.access_key.as_deref(),
            partner_id,
            invoice_total,
        )?;
        if add_stock && !stock_already_imported {
            tx.execute(
                "INSERT INTO erp_nfe_stock_imports(profile_id, fingerprint, access_key) VALUES (?1, ?2, ?3)",
                params![profile_id, fingerprint, parsed.access_key.as_deref()],
            )
            .map_err(storage_error)?;
        }
        tx.commit().map_err(storage_error)?;
        Ok(NfeXmlImportResult {
            issuer_name: parsed.issuer_name,
            issuer_document: parsed.issuer_document,
            partner_id,
            partner_action,
            nfe_id,
            nfe_action,
            invoice_number: parsed.invoice_number,
            series: parsed.series,
            access_key: parsed.access_key,
            total: invoice_total,
            items: result_items,
            created,
            updated,
            unchanged,
            stock_entered: format_stock_quantity(stock_entered),
            stock_already_imported,
        })
    }
}
