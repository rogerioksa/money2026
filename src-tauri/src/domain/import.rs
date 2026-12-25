pub use crate::domain::money::signed_cents;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const MAX_FILE: usize = 2_000_000;
pub const MAX_ROWS: usize = 2000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CsvOptions {
    pub delimiter: String,
    pub decimal: String,
    pub date_format: String,
    pub date_column: usize,
    pub description_column: usize,
    pub amount_column: usize,
    pub type_column: Option<usize>,
    #[serde(default)]
    pub metadata_columns: BTreeMap<String, usize>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedRow {
    pub line: usize,
    pub date: String,
    pub description: String,
    pub amount: i64,
    pub kind: String,
    pub external_id: Option<String>,
    pub notes: Option<String>,
    pub raw_amount: String,
    pub metadata: BTreeMap<String, String>,
}
pub struct ParsedFile {
    pub rows: Vec<ParsedRow>,
    pub currency: Option<String>,
    pub source: String,
    pub card_statement: bool,
}
pub fn check_size(text: &str) -> Result<(), String> {
    if text.len() > MAX_FILE || text.contains('\0') {
        Err("Arquivo inválido ou maior que 2 MB após decodificação.".into())
    } else {
        Ok(())
    }
}

pub fn csv_records(text: &str, delimiter: &str) -> Result<Vec<Vec<String>>, String> {
    check_size(text)?;
    let sep = match delimiter {
        "," => ',',
        ";" => ';',
        "\t" => '\t',
        _ => return Err("Separador CSV inválido.".into()),
    };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut closed = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                    closed = true;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == '"' {
            if !field.is_empty() || closed {
                return Err("CSV com aspas fora de um campo delimitado.".into());
            }
            quoted = true;
        } else if c == sep {
            row.push(std::mem::take(&mut field));
            closed = false;
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.len() > 1 || !row[0].is_empty() {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
            closed = false;
            if rows.len() > MAX_ROWS + 1 {
                return Err("Use arquivos de até 2000 lançamentos.".into());
            }
        } else {
            if closed {
                return Err("CSV contém texto após o fechamento de aspas.".into());
            }
            field.push(c);
        }
        if row.len() >= 100 {
            return Err("CSV excede 100 colunas.".into());
        }
    }
    if quoted {
        return Err("CSV com aspas sem fechamento.".into());
    }
    if !field.is_empty() || !row.is_empty() || closed {
        row.push(field);
        rows.push(row);
    }
    if rows.is_empty() || rows.len() > MAX_ROWS + 1 {
        return Err("CSV vazio ou com mais de 2000 lançamentos.".into());
    }
    Ok(rows)
}

// Não aceita agrupamento de milhares ambíguo. Decimal explicitamente escolhido.

fn civil_date(raw: &str, format: &str) -> String {
    let raw = raw.trim();
    if format == "yyyy-MM-dd" {
        return raw.into();
    }
    let parts: Vec<_> = raw.split('/').collect();
    if parts.len() != 3 {
        return raw.into();
    }
    if format == "dd/MM/yyyy" {
        format!("{}-{}-{}", parts[2], parts[1], parts[0])
    } else {
        format!("{}-{}-{}", parts[2], parts[0], parts[1])
    }
}
fn clean_text(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
pub fn parse_csv(text: &str, options: &CsvOptions) -> Result<ParsedFile, String> {
    let records = csv_records(text, &options.delimiter)?;
    let width = records[0].len();
    if !["yyyy-MM-dd", "dd/MM/yyyy", "MM/dd/yyyy"].contains(&options.date_format.as_str())
        || ![".", ","].contains(&options.decimal.as_str())
    {
        return Err("Formato CSV inválido.".into());
    }
    let mut cols = vec![
        options.date_column,
        options.description_column,
        options.amount_column,
    ];
    if let Some(c) = options.type_column {
        cols.push(c);
    }
    for (key, column) in &options.metadata_columns {
        if ![
            "method",
            "merchant",
            "intermediary",
            "channel",
            "card",
            "invoice",
            "installments",
        ]
        .contains(&key.as_str())
        {
            return Err("Coluna de metadado desconhecida.".into());
        }
        cols.push(*column);
    }
    cols.sort_unstable();
    if cols.iter().any(|c| *c >= width) || cols.windows(2).any(|w| w[0] == w[1]) {
        return Err("Selecione colunas diferentes e existentes para cada campo mapeado.".into());
    }
    let mut result = Vec::new();
    for (index, row) in records.into_iter().enumerate().skip(1) {
        if row.len() != width {
            return Err(format!(
                "Registro {} possui quantidade de colunas diferente do cabeçalho.",
                index + 1
            ));
        }
        let raw = row[options.amount_column].clone();
        let cents = signed_cents(&raw, &options.decimal).unwrap_or(0);
        let kind = if let Some(c) = options.type_column {
            match row[c].trim().to_lowercase().as_str() {
                "income" | "receita" => "income",
                "expense" | "despesa" => "expense",
                "transfer" | "transferência" | "transferencia" => "transfer",
                _ => "invalid",
            }
        } else if cents < 0 {
            "expense"
        } else {
            "income"
        };
        result.push(ParsedRow {
            line: index + 1,
            date: civil_date(&row[options.date_column], &options.date_format),
            description: clean_text(&row[options.description_column]),
            amount: cents.abs(),
            kind: kind.into(),
            external_id: None,
            notes: None,
            raw_amount: raw,
            metadata: options
                .metadata_columns
                .iter()
                .map(|(key, column)| (key.clone(), row[*column].trim().to_owned()))
                .collect(),
        });
    }
    if result.is_empty() {
        return Err("O CSV contém apenas cabeçalho, sem lançamentos.".into());
    }
    Ok(ParsedFile {
        rows: result,
        currency: None,
        source: "CSV: conta selecionada manualmente".into(),
        card_statement: false,
    })
}

fn entities(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let (entity, tail) = after
            .split_once(';')
            .ok_or("Entidade OFX sem fechamento.")?;
        let c = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            s if s.starts_with("#x") => u32::from_str_radix(&s[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .ok_or("Entidade OFX inválida.")?,
            s if s.starts_with('#') => s[1..]
                .parse::<u32>()
                .ok()
                .and_then(char::from_u32)
                .ok_or("Entidade OFX inválida.")?,
            _ => return Err("Entidade OFX não suportada.".into()),
        };
        out.push(c);
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}
// Subconjunto de extratos bancários/cartão OFX XML e SGML: não interpreta DTD,
// scripts, correções, investimentos nem conteúdo de entidades externas.
pub fn parse_ofx(text: &str) -> Result<ParsedFile, String> {
    check_size(text)?;
    let upper = text.to_ascii_uppercase();
    if upper.contains("<!")
        || upper.contains("<CORRECT")
        || upper.contains("<INVSTMT")
        || upper.contains("<STMTTRNP")
        || upper.contains("<CURRENCY>")
        || upper.contains("<ORIGCURRENCY>")
    {
        return Err("OFX com DTD, correções, investimentos, pendentes ou conversão de moeda não suportados.".into());
    }
    let start = upper
        .find("<OFX>")
        .ok_or("Arquivo não contém um documento OFX.")?;
    let mut rest = &text[start..];
    let mut fields = BTreeMap::<String, String>::new();
    let mut current: Option<BTreeMap<String, String>> = None;
    let mut records = Vec::new();
    let mut aggregates = Vec::<String>::new();
    let (mut statements, mut roots, mut root_closed) = (0, 0, false);
    let mut card_statement = false;
    while let Some((before, after)) = rest.split_once('<') {
        if !before.trim().is_empty() {
            return Err("OFX contém texto fora de um campo.".into());
        }
        let (tag, tail) = after.split_once('>').ok_or("Tag OFX sem fechamento.")?;
        let tag = tag.trim().to_ascii_uppercase();
        if !tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'/' || b == b'_')
        {
            return Err("Tag OFX com atributos ou sintaxe não suportada.".into());
        }
        if root_closed {
            return Err("Conteúdo após o fim do OFX.".into());
        }
        let end = tail.find('<').unwrap_or(tail.len());
        let value = tail[..end].trim();
        rest = &tail[end..];
        let name = tag.trim_start_matches('/');
        if ["OFX", "STMTRS", "CCSTMTRS", "BANKTRANLIST", "STMTTRN"].contains(&name) {
            if tag.starts_with('/') {
                if aggregates.pop().as_deref() != Some(name) {
                    return Err("Estrutura OFX incompleta ou fora de ordem.".into());
                }
            } else {
                let parent = aggregates.last().map(String::as_str);
                let valid = match name {
                    "OFX" => parent.is_none(),
                    "STMTRS" | "CCSTMTRS" => parent == Some("OFX"),
                    "BANKTRANLIST" => matches!(parent, Some("STMTRS" | "CCSTMTRS")),
                    "STMTTRN" => parent == Some("BANKTRANLIST"),
                    _ => false,
                };
                if !valid || !value.is_empty() {
                    return Err("Estrutura OFX inválida.".into());
                }
                aggregates.push(name.to_owned());
            }
        }
        match tag.as_str() {
            "OFX" => {
                roots += 1;
            }
            "/OFX" => {
                root_closed = true;
            }
            "STMTRS" | "CCSTMTRS" => {
                statements += 1;
                card_statement = tag == "CCSTMTRS";
            }
            "STMTTRN" => {
                if current.is_some() {
                    return Err("STMTTRN sem fechamento.".into());
                }
                current = Some(BTreeMap::new());
            }
            "/STMTTRN" => {
                records.push(current.take().ok_or("Fechamento STMTTRN inesperado.")?);
                if records.len() > MAX_ROWS {
                    return Err("Use arquivos de até 2000 lançamentos.".into());
                }
            }
            _ => {}
        }
        if !value.is_empty() {
            if tag.starts_with('/') {
                return Err("Texto após fechamento de tag OFX.".into());
            }
            let value = entities(value)?;
            let map = current.as_mut().unwrap_or(&mut fields);
            if map.insert(tag.clone(), value).is_some()
                && [
                    "DTPOSTED", "TRNAMT", "FITID", "CURDEF", "ACCTID", "BANKID", "TRNTYPE", "NAME",
                    "MEMO",
                ]
                .contains(&tag.as_str())
            {
                return Err(format!("Campo OFX duplicado: {tag}."));
            }
        }
    }
    if roots != 1
        || !root_closed
        || !aggregates.is_empty()
        || current.is_some()
        || statements != 1
        || records.is_empty()
    {
        return Err("OFX incompleto ou contém múltiplos extratos. Use um extrato bancário/cartão por arquivo.".into());
    }
    let currency = fields
        .get("CURDEF")
        .ok_or("OFX sem moeda CURDEF.")?
        .trim()
        .to_ascii_uppercase();
    let account = fields
        .get("ACCTID")
        .ok_or("OFX sem identificação ACCTID.")?;
    let bank = fields
        .get("BANKID")
        .or(fields.get("ORG"))
        .map(String::as_str)
        .unwrap_or("");
    let source = format!("OFX — instituição {bank}, conta {account}");
    let mut rows = Vec::new();
    for (index, record) in records.into_iter().enumerate() {
        let get = |key: &str| record.get(key).map(String::as_str).unwrap_or("");
        let posted = get("DTPOSTED");
        let date = if posted.len() >= 8 && posted.as_bytes()[..8].iter().all(u8::is_ascii_digit) {
            format!("{}-{}-{}", &posted[..4], &posted[4..6], &posted[6..8])
        } else {
            posted.into()
        };
        let raw = get("TRNAMT");
        let cents = signed_cents(raw, ".").unwrap_or(0);
        let kind = if get("TRNTYPE") == "XFER" {
            "transfer"
        } else if cents < 0 {
            "expense"
        } else {
            "income"
        };
        let fitid = get("FITID");
        if fitid.is_empty() || fitid.len() > 255 {
            return Err("OFX contém lançamento sem FITID válido.".into());
        }
        let external_id = serde_json::to_string(&(bank, account, fields.get("ACCTTYPE"), fitid))
            .map_err(|e| e.to_string())?;
        rows.push(ParsedRow {
            line: index + 1,
            date,
            description: clean_text(if get("NAME").is_empty() {
                get("MEMO")
            } else {
                get("NAME")
            }),
            amount: cents.abs(),
            kind: kind.into(),
            external_id: Some(external_id),
            notes: (!get("MEMO").is_empty()).then(|| get("MEMO").to_owned()),
            raw_amount: raw.into(),
            metadata: BTreeMap::new(),
        });
    }
    Ok(ParsedFile {
        rows,
        currency: Some(currency),
        source,
        card_statement,
    })
}

// ---------- QIF ----------

fn upper_clean(value: &str) -> String {
    value.trim().to_uppercase()
}

fn make_date(year: i32, month: u32, day: u32) -> Result<String, String> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err(format!("Data inválida: {year:04}-{month:02}-{day:02}."));
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 31,
    };
    if day == 0 || day > max_day {
        return Err(format!("Data inválida: {year:04}-{month:02}-{day:02}."));
    }
    Ok(format!("{year:04}-{month:02}-{day:02}"))
}

fn two_digit_year(year: &str) -> Result<i32, String> {
    let value: i32 = year
        .parse()
        .map_err(|_| format!("Ano inválido: {year:?}."))?;
    if year.len() == 2 {
        Ok(if value > 50 {
            1900 + value
        } else {
            2000 + value
        })
    } else if year.len() == 4 {
        Ok(value)
    } else {
        Err(format!("Ano inválido: {year:?}."))
    }
}

fn parse_qif_date(text: &str) -> Result<String, String> {
    let normalized: String = text
        .trim()
        .replace('\'', "/")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let parts: Vec<&str> = normalized.split(['/', '-', '.']).collect();
    if parts.len() != 3 {
        return Err(format!("data QIF inválida: {text:?}"));
    }
    let parse = |part: &str| -> Result<u32, String> {
        part.parse::<u32>()
            .map_err(|_| format!("data QIF inválida: {text:?}"))
    };
    let a = parse(parts[0])?;
    let b = parse(parts[1])?;
    let c = parse(parts[2])?;
    if parts[0].len() == 4 {
        make_date(a as i32, b, c)
    } else {
        let year = two_digit_year(parts[2])?;
        if a > 12 && b <= 12 {
            make_date(year, b, a)
        } else {
            make_date(year, a, b)
        }
    }
}

fn parse_qif_amount(text: &str) -> Result<i64, String> {
    let cleaned: String = text.chars().filter(|c| *c != '$' && *c != ',').collect();
    if cleaned.trim().is_empty() {
        return Err("valor QIF vazio".into());
    }
    signed_cents(&cleaned, ".").map_err(|_| format!("valor QIF inválido: {text:?}"))
}

fn flush_qif(
    current: &mut BTreeMap<char, String>,
    rows: &mut Vec<ParsedRow>,
) -> Result<(), String> {
    if current.is_empty() {
        return Ok(());
    }
    if !(current.contains_key(&'D') && current.contains_key(&'T')) {
        current.clear();
        return Ok(());
    }
    let mut description = upper_clean(current.get(&'P').map(String::as_str).unwrap_or(""));
    let memo = upper_clean(current.get(&'M').map(String::as_str).unwrap_or(""));
    if !memo.is_empty() && !description.is_empty() && !description.contains(&memo) {
        description = format!("{description} {memo}");
    } else if !memo.is_empty() && description.is_empty() {
        description = memo;
    }
    let amount = parse_qif_amount(current.get(&'T').map(String::as_str).unwrap_or(""))?;
    let date = parse_qif_date(current.get(&'D').map(String::as_str).unwrap_or(""))?;
    let external_id = upper_clean(current.get(&'N').map(String::as_str).unwrap_or(""));
    let raw_category = upper_clean(current.get(&'L').map(String::as_str).unwrap_or(""));
    if rows.len() >= MAX_ROWS {
        return Err("Use arquivos de até 2000 lançamentos.".into());
    }
    rows.push(ParsedRow {
        line: rows.len() + 1,
        date,
        description,
        amount: amount.abs(),
        kind: if amount < 0 { "expense" } else { "income" }.into(),
        external_id: (!external_id.is_empty()).then_some(external_id),
        notes: (!raw_category.is_empty()).then_some(raw_category),
        raw_amount: crate::domain::money::decimal_cents(i128::from(amount)),
        metadata: BTreeMap::new(),
    });
    current.clear();
    Ok(())
}

pub fn parse_qif(content: &str) -> Result<ParsedFile, String> {
    check_size(content)?;
    let mut rows = Vec::new();
    let mut current = BTreeMap::new();
    let mut card_statement = false;
    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix('!') {
            flush_qif(&mut current, &mut rows)?;
            let lower = header.to_lowercase();
            if lower.contains("ccard") || lower.contains("credit") {
                card_statement = true;
            }
            continue;
        }
        let mut chars = line.chars();
        let Some(code) = chars.next() else { continue };
        let value = chars.as_str().trim().to_string();
        if code == '^' {
            flush_qif(&mut current, &mut rows)?;
            continue;
        }
        if ['D', 'T', 'P', 'M', 'N', 'L'].contains(&code) {
            current.insert(code, value);
        }
    }
    flush_qif(&mut current, &mut rows)?;
    if rows.is_empty() {
        return Err("Formato QIF não reconhecido.".into());
    }
    Ok(ParsedFile {
        rows,
        currency: None,
        source: if card_statement {
            "QIF — fatura de cartão".into()
        } else {
            "QIF — extrato importado".into()
        },
        card_statement,
    })
}

// ---------- texto colado (extrato ou fatura) ----------

fn br_money_abs_cents(text: &str) -> Option<i64> {
    let cleaned: String = text
        .trim()
        .replace("R$", "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let normalized = cleaned.replace('.', "").replace(',', ".");
    signed_cents(&normalized, ".").ok().map(i64::abs)
}

/// Encontra o primeiro valor monetário BR no texto: (início, fim, centavos assinados).
fn find_br_amount(text: &str) -> Option<(usize, usize, i64)> {
    let bytes = text.as_bytes();
    let mut comma = 0usize;
    while comma < bytes.len() {
        if bytes[comma] == b',' {
            let frac_ok = comma + 2 < bytes.len()
                && bytes[comma + 1].is_ascii_digit()
                && bytes[comma + 2].is_ascii_digit()
                && (comma + 3 >= bytes.len() || !bytes[comma + 3].is_ascii_digit());
            if frac_ok {
                let mut start = comma;
                while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
                    start -= 1;
                }
                if start < comma {
                    let mut token_start = start;
                    let mut sign: i64 = 1;
                    let mut cursor = start;
                    while cursor > 0 && bytes[cursor - 1] == b' ' {
                        cursor -= 1;
                        token_start = cursor;
                    }
                    if cursor >= 2 && text[..cursor].to_uppercase().ends_with("R$") {
                        token_start = cursor - 2;
                        let mut before = text[..token_start].trim_end();
                        if before.ends_with('-') {
                            sign = -1;
                            token_start = before.len() - 1;
                            let _ = &mut before;
                        }
                    } else if cursor > 0 && bytes[cursor - 1] == b'-' {
                        sign = -1;
                        token_start = cursor - 1;
                    }
                    let value_end = comma + 3;
                    let token = &text[start..value_end];
                    if let Some(abs) = br_money_abs_cents(token) {
                        return Some((token_start, value_end, sign * abs));
                    }
                }
            }
        }
        comma += 1;
    }
    None
}

fn find_date_pattern(text: &str) -> Option<(usize, usize, [String; 3])> {
    let bytes = text.as_bytes();
    let is_sep = |b: u8| b == b'/' || b == b'.' || b == b'-';
    let mut i = 0usize;
    while i + 9 < bytes.len() {
        if bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && is_sep(bytes[i + 2])
            && bytes[i + 3].is_ascii_digit()
            && bytes[i + 4].is_ascii_digit()
            && is_sep(bytes[i + 5])
            && bytes[i + 6].is_ascii_digit()
            && bytes[i + 7].is_ascii_digit()
            && bytes[i + 8].is_ascii_digit()
            && bytes[i + 9].is_ascii_digit()
        {
            let raw = &text[i..i + 10];
            let parts: Vec<String> = raw
                .split(['/', '.', '-'])
                .map(|part| part.to_string())
                .collect();
            if parts.len() == 3 {
                return Some((
                    i,
                    i + 10,
                    [parts[0].clone(), parts[1].clone(), parts[2].clone()],
                ));
            }
        }
        i += 1;
    }
    None
}

fn find_short_date_pattern(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i + 4 < bytes.len() {
        if bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && (bytes[i + 2] == b'/' || bytes[i + 2] == b'.' || bytes[i + 2] == b'-')
            && bytes[i + 3].is_ascii_digit()
            && bytes[i + 4].is_ascii_digit()
        {
            let after_ok = i + 5 >= bytes.len() || !bytes[i + 5].is_ascii_digit();
            let sep_after = i + 5 < bytes.len() && matches!(bytes[i + 5], b'/' | b'.' | b'-');
            if after_ok && !sep_after {
                return Some((i, i + 5));
            }
        }
        i += 1;
    }
    None
}

fn parse_pasted_date(raw: &str) -> Result<String, String> {
    let parts: Vec<&str> = raw.split(['/', '.', '-']).collect();
    if parts.len() != 3 {
        return Err(format!("data do extrato inválida: {raw:?}"));
    }
    let mut day: u32 = parts[0]
        .parse()
        .map_err(|_| format!("data do extrato inválida: {raw:?}"))?;
    let mut month: u32 = parts[1]
        .parse()
        .map_err(|_| format!("data do extrato inválida: {raw:?}"))?;
    let year: i32 = parts[2]
        .parse()
        .map_err(|_| format!("data do extrato inválida: {raw:?}"))?;
    if !(1..=12).contains(&month) {
        std::mem::swap(&mut day, &mut month);
    }
    make_date(year, month, day)
}

fn parse_short_pasted_date(raw: &str, reference_year: i32) -> Option<String> {
    let parts: Vec<&str> = raw.split(['/', '.', '-']).collect();
    if parts.len() != 2 {
        return None;
    }
    let mut day: u32 = parts[0].parse().ok()?;
    let mut month: u32 = parts[1].parse().ok()?;
    if !(1..=12).contains(&month) {
        std::mem::swap(&mut day, &mut month);
    }
    make_date(reference_year, month, day).ok()
}

fn is_pasted_noise_line(lower: &str) -> bool {
    lower.starts_with("data")
        || lower.starts_with("descri")
        || lower.starts_with("valor")
        || lower.starts_with("saldo")
        || lower.starts_with("compra")
        || lower.starts_with("parcelamento")
        || lower.starts_with("pagamento")
        || lower.starts_with("despesas")
        || lower.starts_with("lançamentos no cartão")
        || lower.starts_with("lancamentos no cartao")
        || lower.starts_with("total")
        || lower.starts_with("valor total")
        || lower.starts_with("próxima fatura")
        || lower.starts_with("proxima fatura")
        || lower.starts_with("demais faturas")
        || lower.starts_with("compras parceladas")
}

fn compact_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_installment_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 5
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b'/'
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
}

fn installment_count_from_text(text: &str) -> Option<u32> {
    text.split_whitespace().find_map(|token| {
        if !is_installment_token(token) {
            return None;
        }
        let current: u32 = token[..2].parse().ok()?;
        let total: u32 = token[3..].parse().ok()?;
        (current >= 1 && total >= 2 && current <= total && total <= 120).then_some(total)
    })
}

fn clean_pasted_description(raw: &str) -> String {
    let mut text = raw
        .trim()
        .trim_start_matches(['\u{1f4c4}', '\u{1f4cb}', '\u{feff}'])
        .trim()
        .trim_end_matches('-')
        .trim()
        .to_string();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.len() >= 2 && is_installment_token(tokens[0]) {
        text = tokens[1..].join(" ");
    }
    compact_spaces(&text)
}

fn pasted_reference_year(content: &str, fallback_year: i32) -> i32 {
    find_date_pattern(content)
        .and_then(|(_, _, parts)| parts[2].parse::<i32>().ok())
        .unwrap_or(fallback_year)
}

pub fn parse_pasted_text_with_year(
    content: &str,
    fallback_year: i32,
) -> Result<ParsedFile, String> {
    check_size(content)?;
    let explicit_year = pasted_reference_year(content, fallback_year);
    let lower_content = content.to_lowercase();
    let mut card_hint = [
        "fatura",
        "cartão",
        "cartao",
        "compras parceladas",
        "lançamentos no cartão",
        "lancamentos no cartao",
    ]
    .iter()
    .any(|needle| lower_content.contains(needle));
    let mut rows: Vec<ParsedRow> = Vec::new();
    let mut installments: Vec<Option<u32>> = Vec::new();

    for raw_line in content.lines() {
        let line = compact_spaces(raw_line);
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        if is_pasted_noise_line(&lower) {
            continue;
        }
        let full_date = find_date_pattern(&line);
        let short_date = if full_date.is_none() {
            find_short_date_pattern(&line)
        } else {
            None
        };
        let (date, body_start, is_short) = if let Some((start, end, _)) = full_date {
            (parse_pasted_date(&line[start..end])?, end, false)
        } else if let Some((start, end)) = short_date {
            let Some(parsed) = parse_short_pasted_date(&line[start..end], explicit_year) else {
                continue;
            };
            (parsed, end, true)
        } else {
            if find_br_amount(&line).is_none() {
                if let Some(last) = rows.last_mut() {
                    let cleaned = clean_pasted_description(&line);
                    if !cleaned.is_empty()
                        && !is_pasted_noise_line(&cleaned.to_lowercase())
                        && !last.description.contains(&cleaned.to_uppercase())
                    {
                        last.description =
                            compact_spaces(&format!("{} {}", last.description, cleaned))
                                .to_uppercase();
                    }
                }
            }
            continue;
        };
        if is_short {
            card_hint = true;
        }
        let body = &line[body_start..];
        let Some((amount_start, amount_end, amount)) = find_br_amount(body) else {
            continue;
        };
        let installment = installment_count_from_text(&body[..amount_start]);
        let before = clean_pasted_description(&body[..amount_start]);
        let after = clean_pasted_description(&body[amount_end..]);
        if before.is_empty() && after.is_empty() {
            continue;
        }
        let mut description = if !before.is_empty() {
            before.clone()
        } else {
            after.clone()
        };
        if !before.is_empty() && !after.is_empty() {
            let mut rest = after.clone();
            if let Some((start, end, _)) = find_br_amount(&rest) {
                if start == 0 {
                    rest = clean_pasted_description(&rest[end..]);
                }
            }
            if !rest.is_empty() && !description.contains(&rest) {
                description = format!("{description} {rest}").trim().to_string();
            }
            description = compact_spaces(&description);
        }
        if description.is_empty() {
            description = "LANÇAMENTO".into();
        }
        // Extrato bancário: negativo é saída. Fatura de cartão: despesas vêm
        // sem sinal e pagamentos/créditos vêm negativos.
        let card_line = card_hint || is_short;
        let (final_amount, kind, raw_signed) = if card_line {
            if amount > 0 {
                (amount, "expense", -amount)
            } else {
                (amount.abs(), "income", amount)
            }
        } else if amount < 0 {
            (amount.abs(), "expense", amount)
        } else {
            (amount, "income", amount)
        };
        if rows.len() >= MAX_ROWS {
            return Err("Use arquivos de até 2000 lançamentos.".into());
        }
        rows.push(ParsedRow {
            line: rows.len() + 1,
            date,
            description: upper_clean(&description),
            amount: final_amount,
            kind: kind.into(),
            external_id: None,
            notes: None,
            raw_amount: crate::domain::money::decimal_cents(i128::from(raw_signed)),
            metadata: BTreeMap::new(),
        });
        installments.push(installment);
    }
    if rows.is_empty() {
        return Err("formato de texto colado não reconhecido".into());
    }
    if card_hint {
        for (row, installment) in rows.iter_mut().zip(installments) {
            row.metadata
                .insert("installments".into(), installment.unwrap_or(1).to_string());
        }
    }
    Ok(ParsedFile {
        rows,
        currency: None,
        source: if card_hint {
            "Texto colado — fatura de cartão".into()
        } else {
            "Texto colado — extrato bancário".into()
        },
        card_statement: card_hint,
    })
}

#[cfg(test)]
mod tests;
