//! Importação de produtos a partir do XML de NF-e (modelo nacional 4.00).
//! Faz somente leitura do XML; os produtos são gravados no perfil Empresa ativo.
use super::erp::{ensure_business, products};
use super::Database;
use crate::domain::MAX_CENTS;
use quick_xml::events::Event;
use quick_xml::Reader;
use rusqlite::{params, TransactionBehavior};
use serde::Serialize;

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
    pub quantity: i64,
    pub unit_price: i64,
    pub total: i64,
    pub action: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NfeXmlImportResult {
    pub issuer_name: Option<String>,
    pub issuer_document: Option<String>,
    pub invoice_number: Option<String>,
    pub series: Option<String>,
    pub access_key: Option<String>,
    pub items: Vec<NfeXmlProductItem>,
    pub created: i64,
    pub updated: i64,
    pub unchanged: i64,
    pub stock_entered: i64,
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
            if let Some(hex) = other.strip_prefix("#x").or_else(|| other.strip_prefix("#X")) {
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
    in_emit: bool,
    in_ide: bool,
    in_prod: bool,
    tag: &str,
    text: &str,
) {
    if text.is_empty() {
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
            "serie" => parsed
                .series
                .get_or_insert_with(String::new)
                .push_str(text),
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
                "qCom" => item.quantity_raw.get_or_insert_with(String::new).push_str(text),
                "vUnCom" => item.unit_price_raw.get_or_insert_with(String::new).push_str(text),
                "vProd" => item.total_raw.get_or_insert_with(String::new).push_str(text),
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
                    in_emit,
                    in_ide,
                    in_prod,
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
                    in_emit,
                    in_ide,
                    in_prod,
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

impl Database {
    pub fn import_nfe_xml_products(
        &mut self,
        xml: String,
        add_stock: bool,
    ) -> Result<NfeXmlImportResult, String> {
        let profile_id = ensure_business(self)?;
        let parsed = parse_nfe(&xml)?;
        if parsed.items.is_empty() {
            return Err("Nenhum produto encontrado no XML de NF-e.".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let today: String = tx
            .query_row("SELECT date('now','localtime')", [], |row| row.get(0))
            .map_err(storage_error)?;
        let stock_date = parsed
            .issue_date
            .clone()
            .unwrap_or_else(|| today.clone());
        let mut existing = products(&tx, profile_id)?;
        let mut result_items: Vec<NfeXmlProductItem> = Vec::new();
        let mut created = 0i64;
        let mut updated = 0i64;
        let mut unchanged = 0i64;
        let mut stock_entered = 0i64;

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
            let unit_price = parse_decimal_rounded(
                item.unit_price_raw.as_deref().unwrap_or(""),
                2,
            )?
            .clamp(0, MAX_CENTS);
            let quantity = parse_decimal_rounded(item.quantity_raw.as_deref().unwrap_or(""), 0)?
                .max(0);
            let total = match item.total_raw.as_deref() {
                Some(raw) if !raw.trim().is_empty() => {
                    parse_decimal_rounded(raw, 2)?.clamp(0, MAX_CENTS)
                }
                _ => quantity
                    .checked_mul(unit_price)
                    .map(|value| value.clamp(0, MAX_CENTS))
                    .unwrap_or(0),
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
                matched = existing
                    .iter()
                    .position(|p| p.name.to_lowercase() == lower);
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
                    stock_quantity: 0,
                    active: true,
                    created_at: String::new(),
                    updated_at: String::new(),
                });
                created += 1;
                (id, "created")
            };

            if add_stock && quantity > 0 {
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
                tx.execute(
                    "UPDATE erp_products SET stock_quantity = stock_quantity + ?1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                    params![quantity, product_id, profile_id],
                )
                .map_err(storage_error)?;
                if let Some(product) = existing.iter_mut().find(|p| p.id == product_id) {
                    product.stock_quantity += quantity;
                }
                tx.execute(
                    "INSERT INTO erp_stock_movements(profile_id, product_id, kind, quantity, date, description) VALUES (?1, ?2, 'in', ?3, ?4, ?5)",
                    params![profile_id, product_id, quantity, stock_date, description],
                )
                .map_err(storage_error)?;
                stock_entered += quantity;
            }

            result_items.push(NfeXmlProductItem {
                product_id,
                code,
                barcode,
                name,
                unit,
                quantity,
                unit_price,
                total,
                action: action.to_string(),
            });
        }

        if result_items.is_empty() {
            return Err("Nenhum produto encontrado no XML de NF-e.".into());
        }
        tx.commit().map_err(storage_error)?;
        Ok(NfeXmlImportResult {
            issuer_name: parsed.issuer_name,
            issuer_document: parsed.issuer_document,
            invoice_number: parsed.invoice_number,
            series: parsed.series,
            access_key: parsed.access_key,
            items: result_items,
            created,
            updated,
            unchanged,
            stock_entered,
        })
    }
}
