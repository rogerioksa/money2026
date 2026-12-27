//! Portagem fiel do importador do Money 2026 legado (`services/importer.py`).
//!
//! Estrutura interna comum: `ImportedTransaction(date_iso, amount_cents, ...)`,
//! com `amount_cents` assinado do ponto de vista da conta importada
//! (negativo = saída). Diferente do parser rígido herdado do Dinheirovisky,
//! detecta o formato pelo conteúdo/extensão e aceita QIF, OFX SGML/XML,
//! CSV com cabeçalho e texto colado bancário pt-BR.

use crate::domain::MAX_CENTS;
use serde::{Deserialize, Serialize};

pub const MAX_FILE: usize = 2_000_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedTransaction {
    pub date: String, // ISO AAAA-MM-DD
    pub amount: i64,  // centavos assinados
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub memo: String,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub raw_category: String,
}

#[derive(Clone, Copy)]
enum Rounding {
    HalfUp,
    HalfEven,
}

fn norm(value: &str) -> String {
    value.trim().to_uppercase()
}

fn compact_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn check_size(content: &str) -> Result<(), String> {
    if content.len() > MAX_FILE || content.contains('\0') {
        return Err("Arquivo inválido ou maior que 2 MB após decodificação.".into());
    }
    Ok(())
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn zfill2(value: &str) -> String {
    if value.len() < 2 {
        format!("0{value}")
    } else {
        value.to_owned()
    }
}

fn validate_iso_date(iso: &str) -> Result<String, String> {
    let bytes = iso.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return Err(format!("data inválida: {iso:?}"));
    }
    let year: i32 = iso[..4]
        .parse()
        .map_err(|_| format!("data inválida: {iso:?}"))?;
    let month: u32 = iso[5..7]
        .parse()
        .map_err(|_| format!("data inválida: {iso:?}"))?;
    let day: u32 = iso[8..10]
        .parse()
        .map_err(|_| format!("data inválida: {iso:?}"))?;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    };
    if year == 0 || day == 0 || day > max_day {
        return Err(format!("data inválida: {iso:?}"));
    }
    Ok(iso.to_owned())
}

/// Converte decimal textual em centavos inteiros, sem float (equivalente a
/// `(Decimal(text) * 100).to_integral_value(...)` do legado).
fn decimal_to_cents(text: &str, rounding: Rounding) -> Result<i64, String> {
    let trimmed = text.trim();
    let (negative, unsigned) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };
    if unsigned.is_empty() || !unsigned.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(format!("valor monetário inválido: {text:?}"));
    }
    let mut parts = unsigned.split('.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next().unwrap_or("");
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || parts.next().is_some() {
        return Err(format!("valor monetário inválido: {text:?}"));
    }
    let whole_value = whole
        .parse::<i128>()
        .map_err(|_| format!("valor monetário inválido: {text:?}"))?;
    let mut cents = whole_value
        .checked_mul(100)
        .ok_or_else(|| format!("valor monetário inválido: {text:?}"))?;
    if !fraction.is_empty() {
        let f = fraction.as_bytes();
        cents += i128::from(f[0] - b'0') * 10;
        if f.len() > 1 {
            cents += i128::from(f[1] - b'0');
        }
        if f.len() > 2 {
            let third = i128::from(f[2] - b'0');
            let rest_nonzero = f[3..].iter().any(|b| *b != b'0');
            let round_up = third > 5
                || (third == 5
                    && match rounding {
                        Rounding::HalfUp => true,
                        Rounding::HalfEven => rest_nonzero || cents % 2 != 0,
                    });
            if round_up {
                cents += 1;
            }
        }
    }
    if cents > i128::from(MAX_CENTS) {
        return Err(format!("valor monetário inválido: {text:?}"));
    }
    Ok(if negative {
        -(cents as i64)
    } else {
        cents as i64
    })
}

// ---------- QIF ----------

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
    let to_int = |p: &str| -> Result<u32, String> {
        p.parse::<u32>()
            .map_err(|_| format!("data QIF inválida: {text:?}"))
    };
    let first = to_int(parts[0])?;
    let second = to_int(parts[1])?;
    let (year, month, day) = if parts[0].len() == 4 {
        (parts[0], parts[1], parts[2])
    } else if first > 12 && second <= 12 {
        (parts[2], parts[1], parts[0])
    } else {
        (parts[2], parts[0], parts[1])
    };
    let year = if year.len() == 2 {
        let y: u32 = year
            .parse()
            .map_err(|_| format!("data QIF inválida: {text:?}"))?;
        if y > 50 {
            format!("19{year}")
        } else {
            format!("20{year}")
        }
    } else {
        year.to_owned()
    };
    let iso = format!("{year}-{}-{}", zfill2(month), zfill2(day));
    validate_iso_date(&iso).map_err(|_| format!("data QIF inválida: {text:?}"))
}

fn parse_qif_amount(text: &str) -> Result<i64, String> {
    let cleaned: String = text.chars().filter(|c| *c != '$' && *c != ',').collect();
    if cleaned.trim().is_empty() {
        return Err("valor QIF vazio".into());
    }
    decimal_to_cents(&cleaned, Rounding::HalfEven)
        .map_err(|_| format!("valor QIF inválido: {text:?}"))
}

fn flush_qif(
    current: &mut std::collections::BTreeMap<char, String>,
    result: &mut Vec<ImportedTransaction>,
) -> Result<(), String> {
    if current.is_empty() {
        return Ok(());
    }
    if !current.contains_key(&'D') || !current.contains_key(&'T') {
        current.clear();
        return Ok(());
    }
    let mut description = norm(current.get(&'P').map(String::as_str).unwrap_or(""));
    let memo = norm(current.get(&'M').map(String::as_str).unwrap_or(""));
    if !memo.is_empty() && description.is_empty() {
        description = memo;
    } else if !memo.is_empty() && !description.contains(&memo) {
        description = format!("{description} {memo}");
    }
    result.push(ImportedTransaction {
        date: parse_qif_date(current.get(&'D').map(String::as_str).unwrap_or(""))?,
        amount: parse_qif_amount(current.get(&'T').map(String::as_str).unwrap_or(""))?,
        description,
        memo: String::new(),
        external_id: norm(current.get(&'N').map(String::as_str).unwrap_or("")),
        raw_category: norm(current.get(&'L').map(String::as_str).unwrap_or("")),
    });
    current.clear();
    Ok(())
}

pub fn parse_qif(content: &str) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let mut result = Vec::new();
    let mut current = std::collections::BTreeMap::<char, String>::new();
    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            continue;
        }
        if line.starts_with('!') {
            flush_qif(&mut current, &mut result)?;
            continue;
        }
        let mut chars = line.chars();
        let code = chars.next().unwrap();
        let value = chars.as_str().trim().to_owned();
        if code == '^' {
            flush_qif(&mut current, &mut result)?;
            continue;
        }
        if matches!(code, 'D' | 'T' | 'P' | 'M' | 'N' | 'L') {
            current.insert(code, value);
        }
    }
    flush_qif(&mut current, &mut result)?;
    Ok(result)
}

// ---------- OFX ----------

fn ofx_date(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.len() < 8 || !trimmed.as_bytes()[..8].iter().all(u8::is_ascii_digit) {
        return Err(format!("data OFX inválida: {text:?}"));
    }
    let iso = format!("{}-{}-{}", &trimmed[..4], &trimmed[4..6], &trimmed[6..8]);
    validate_iso_date(&iso).map_err(|_| format!("data OFX inválida: {text:?}"))
}

fn ofx_amount(text: &str) -> Result<i64, String> {
    let cleaned = text.trim().replace(',', "");
    if cleaned.is_empty() {
        return Err("valor OFX vazio".into());
    }
    decimal_to_cents(&cleaned, Rounding::HalfEven)
        .map_err(|_| format!("valor OFX inválido: {text:?}"))
}

fn starts_with_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    haystack.len() >= needle.len()
        && haystack
            .as_bytes()
            .iter()
            .zip(needle.as_bytes())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// Equivalente a `re.split(r"</?STMTTRN>", content, flags=re.IGNORECASE)[1:]`.
fn split_stmttrn(content: &str) -> Vec<&str> {
    let bytes = content.as_bytes();
    let mut blocks = Vec::new();
    let mut last_end = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let rest = &content[i..];
            let tag_len = if starts_with_ignore_ascii_case(rest, "<STMTTRN>") {
                9
            } else if starts_with_ignore_ascii_case(rest, "</STMTTRN>") {
                10
            } else {
                0
            };
            if tag_len > 0 {
                blocks.push(&content[last_end..i]);
                last_end = i + tag_len;
                i = last_end;
                continue;
            }
        }
        i += 1;
    }
    blocks
}

/// Primeira ocorrência de `<TAG>([^<\r\n]+)` (case-insensitive).
fn ofx_field<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let bytes = block.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' && starts_with_ignore_ascii_case(&block[i..], &open) {
            let start = i + open.len();
            let mut end = start;
            while end < bytes.len()
                && bytes[end] != b'<'
                && bytes[end] != b'\r'
                && bytes[end] != b'\n'
            {
                end += 1;
            }
            if end > start {
                return Some(block[start..end].trim());
            }
            i = start;
        } else {
            i += 1;
        }
    }
    None
}

pub fn parse_ofx(content: &str) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let mut transactions = Vec::new();
    for block in split_stmttrn(content) {
        let Some(posted) = ofx_field(block, "DTPOSTED") else {
            continue;
        };
        let Some(amount_raw) = ofx_field(block, "TRNAMT") else {
            continue;
        };
        let name = norm(ofx_field(block, "NAME").unwrap_or(""));
        let memo = norm(ofx_field(block, "MEMO").unwrap_or(""));
        let mut description = if name.is_empty() { memo.clone() } else { name };
        if !memo.is_empty() && !description.contains(&memo) {
            description = format!("{description} {memo}");
        }
        transactions.push(ImportedTransaction {
            date: ofx_date(posted)?,
            amount: ofx_amount(amount_raw)?,
            description,
            memo: String::new(),
            external_id: norm(ofx_field(block, "FITID").unwrap_or("")),
            raw_category: String::new(),
        });
    }
    Ok(transactions)
}

// ---------- texto colado (banco) ----------

/// Encontra `\d{2}[/.\-]\d{2}[/.\-]\d{4}` e devolve (início, fim).
fn find_date_pattern(text: &str) -> Option<(usize, usize)> {
    let b = text.as_bytes();
    let sep = |c: u8| c == b'/' || c == b'.' || c == b'-';
    let mut i = 0;
    while i + 9 < b.len() {
        if b[i].is_ascii_digit()
            && b[i + 1].is_ascii_digit()
            && sep(b[i + 2])
            && b[i + 3].is_ascii_digit()
            && b[i + 4].is_ascii_digit()
            && sep(b[i + 5])
            && b[i + 6].is_ascii_digit()
            && b[i + 7].is_ascii_digit()
            && b[i + 8].is_ascii_digit()
            && b[i + 9].is_ascii_digit()
        {
            return Some((i, i + 10));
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
    let mut day = parts[0];
    let mut month = parts[1];
    let year = parts[2];
    let month_num: u32 = month
        .parse()
        .map_err(|_| format!("data do extrato inválida: {raw:?}"))?;
    if !(1..=12).contains(&month_num) {
        std::mem::swap(&mut day, &mut month);
    }
    let iso = format!("{year}-{}-{}", zfill2(month), zfill2(day));
    validate_iso_date(&iso).map_err(|_| format!("data do extrato inválida: {raw:?}"))
}

/// Confere se a parte inteira de um valor BR usa agrupamento válido:
/// `\d+` ou `\d{1,3}(\.\d{3})+`.
fn valid_br_integer_part(part: &str) -> bool {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return false;
    }
    if !part.contains('.') {
        return true;
    }
    let groups: Vec<&str> = part.split('.').collect();
    if groups.is_empty()
        || groups[0].is_empty()
        || groups[0].len() > 3
        || !groups[0].bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    groups[1..]
        .iter()
        .all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
}

/// Primeiro valor BR no texto: `(início, fim, centavos assinados)`.
/// Equivalente a `(?P<sign>-)?(?:R\$\s*)?(?P<value>\d{1,3}(?:\.\d{3})*,\d{2}|\d+,\d{2})`.
fn find_br_amount(text: &str) -> Option<(usize, usize, i64)> {
    let b = text.as_bytes();
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == b','
            && b[i + 1].is_ascii_digit()
            && b[i + 2].is_ascii_digit()
            && (i + 3 >= b.len() || !b[i + 3].is_ascii_digit())
        {
            let mut start = i;
            while start > 0 && (b[start - 1].is_ascii_digit() || b[start - 1] == b'.') {
                start -= 1;
            }
            if start < i && valid_br_integer_part(&text[start..i]) {
                let abs = decimal_to_cents(
                    &format!(
                        "{},{}{}",
                        &text[start..i],
                        b[i + 1] as char,
                        b[i + 2] as char
                    )
                    .replace('.', "")
                    .replace(',', "."),
                    Rounding::HalfUp,
                )
                .ok()?
                .abs();
                let mut token_start = start;
                let mut sign: i64 = 1;
                let mut cursor = start;
                while cursor > 0 && b[cursor - 1] == b' ' {
                    cursor -= 1;
                    token_start = cursor;
                }
                if cursor >= 2 && starts_with_ignore_ascii_case(&text[cursor - 2..cursor], "R$") {
                    token_start = cursor - 2;
                    let before = text[..token_start].trim_end();
                    if before.ends_with('-') {
                        sign = -1;
                        token_start = before.len() - 1;
                    }
                } else if cursor > 0 && b[cursor - 1] == b'-' {
                    sign = -1;
                    token_start = cursor - 1;
                }
                return Some((token_start, i + 3, sign * abs));
            }
        }
        i += 1;
    }
    None
}

/// Remove da descrição o saldo subsequente: `^(?:R\$\s*)?\d{1,3}(?:\.\d{3})*,\d{2}\s*`.
fn strip_leading_balance(text: &str) -> String {
    let mut cursor = 0;
    if text.len() >= 2 && starts_with_ignore_ascii_case(&text[..2], "R$") {
        cursor = 2;
        while cursor < text.len() && text.as_bytes()[cursor] == b' ' {
            cursor += 1;
        }
    }
    let b = text.as_bytes();
    let mut comma = cursor;
    while comma < b.len() && (b[comma].is_ascii_digit() || b[comma] == b'.') {
        comma += 1;
    }
    if comma > cursor
        && comma + 2 < b.len()
        && b[comma] == b','
        && b[comma + 1].is_ascii_digit()
        && b[comma + 2].is_ascii_digit()
        && (comma + 3 >= b.len() || !b[comma + 3].is_ascii_digit())
    {
        let integer_part = &text[cursor..comma];
        if valid_br_integer_part(integer_part)
            && (integer_part.len() <= 3 || integer_part.contains('.'))
        {
            let mut end = comma + 3;
            while end < b.len() && (b[end] == b' ' || b[end] == b'\t') {
                end += 1;
            }
            return text[end..].trim().to_owned();
        }
    }
    text.to_owned()
}

fn is_pasted_header_line(lower: &str) -> bool {
    lower.starts_with("data")
        || lower.starts_with("descrição")
        || lower.starts_with("descricao")
        || lower.starts_with("valor")
        || lower.starts_with("saldo")
}

pub fn parse_pasted_text(content: &str) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let mut rows = Vec::new();
    for raw_line in content.lines() {
        let line = compact_spaces(raw_line);
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        if is_pasted_header_line(&lower) {
            continue;
        }
        let Some((date_start, date_end)) = find_date_pattern(&line) else {
            continue;
        };
        let date = parse_pasted_date(&line[date_start..date_end])?;
        let body = line[date_end..].trim();
        let Some((amount_start, amount_end, amount)) = find_br_amount(body) else {
            continue;
        };
        let before = norm(body[..amount_start].trim().trim_end_matches('-').trim());
        let after = norm(&strip_leading_balance(body[amount_end..].trim()));
        if before.is_empty() {
            continue;
        }
        let mut description = before;
        if !after.is_empty() && !description.contains(&after) {
            description = format!("{description} {after}").trim().to_owned();
        }
        rows.push(ImportedTransaction {
            date,
            amount,
            description,
            ..Default::default()
        });
    }
    if rows.is_empty() {
        return Err("formato de texto colado não reconhecido".into());
    }
    Ok(rows)
}

// ---------- CSV ----------

fn csv_rows(content: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = content.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delimiter {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|cell| !cell.trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            field.push(c);
        }
    }
    row.push(field);
    if row.iter().any(|cell| !cell.trim().is_empty()) {
        rows.push(row);
    }
    rows
}

/// Equivalente a `re.search(r"\d{1,2}[/.\-]\d{1,2}[/.\-]\d{2,4}", value)`.
fn find_csv_date_span(value: &str) -> Option<(usize, usize)> {
    let b = value.as_bytes();
    let sep = |c: u8| c == b'/' || c == b'.' || c == b'-';
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let mut p = i;
            while p < b.len() && b[p].is_ascii_digit() && p - i < 2 {
                p += 1;
            }
            if p < b.len() && sep(b[p]) {
                let s2 = p + 1;
                let mut q = s2;
                while q < b.len() && b[q].is_ascii_digit() && q - s2 < 2 {
                    q += 1;
                }
                if q > s2 && q < b.len() && sep(b[q]) {
                    let s3 = q + 1;
                    let mut r = s3;
                    while r < b.len() && b[r].is_ascii_digit() && r - s3 < 4 {
                        r += 1;
                    }
                    if r - s3 >= 2 {
                        return Some((i, r));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_csv_date(text: &str) -> Result<String, String> {
    let value = text.trim();
    if value.len() >= 10
        && value.as_bytes()[..4].iter().all(u8::is_ascii_digit)
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[5..7].iter().all(u8::is_ascii_digit)
        && value.as_bytes()[7] == b'-'
        && value.as_bytes()[8..10].iter().all(u8::is_ascii_digit)
    {
        return validate_iso_date(&value[..10]).map_err(|_| format!("data CSV inválida: {text:?}"));
    }
    let Some((start, end)) = find_csv_date_span(value) else {
        return Err(format!("data CSV inválida: {text:?}"));
    };
    let parts: Vec<&str> = value[start..end].split(['/', '.', '-']).collect();
    if parts.len() != 3 {
        return Err(format!("data CSV inválida: {text:?}"));
    }
    let mut day = parts[0].to_owned();
    let mut month = parts[1].to_owned();
    let year = if parts[2].len() == 2 {
        let y: u32 = parts[2]
            .parse()
            .map_err(|_| format!("data CSV inválida: {text:?}"))?;
        if y > 50 {
            format!("19{}", parts[2])
        } else {
            format!("20{}", parts[2])
        }
    } else {
        parts[2].to_owned()
    };
    let month_num: u32 = month
        .parse()
        .map_err(|_| format!("data CSV inválida: {text:?}"))?;
    if !(1..=12).contains(&month_num) {
        std::mem::swap(&mut day, &mut month);
    }
    let iso = format!("{year}-{}-{}", zfill2(&month), zfill2(&day));
    validate_iso_date(&iso).map_err(|_| format!("data CSV inválida: {text:?}"))
}

fn parse_csv_amount(text: &str) -> Result<i64, String> {
    let mut value = text
        .trim()
        .replace("R$", "")
        .replace([' ', '\u{00a0}'], "");
    if value.is_empty() {
        return Err("valor CSV vazio".into());
    }
    let negative = value.starts_with('-') || value.starts_with('(');
    value = value
        .trim_matches(|c| c == '(' || c == ')')
        .trim_start_matches(['+', '-'])
        .to_owned();
    if value.contains(',') {
        value = value.replace('.', "").replace(',', ".");
    }
    let cents = decimal_to_cents(&value, Rounding::HalfEven)
        .map_err(|_| format!("valor monetário inválido: {text:?}"))?;
    Ok(if negative { -cents } else { cents })
}

fn find_csv_date_cell(cell: &str) -> bool {
    find_csv_date_span(cell).is_some()
}

pub fn parse_csv(content: &str) -> Result<Vec<ImportedTransaction>, String> {
    let content = content.trim_start_matches('\u{feff}');
    let first = content
        .lines()
        .find(|line| !line.trim().is_empty())
        .ok_or("conteúdo CSV vazio")?;
    let delimiter = if first.contains(';') {
        ';'
    } else if first.contains(',') {
        ','
    } else {
        ';'
    };
    let rows = csv_rows(content, delimiter);
    if rows.is_empty() {
        return Err("conteúdo CSV vazio".into());
    }

    // Ignora linhas de preâmbulo até encontrar o cabeçalho real.
    let mut header_row_index = 0;
    for (idx, row) in rows.iter().enumerate() {
        let joined = row
            .iter()
            .map(|cell| cell.trim().to_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        if joined.contains("data")
            && (joined.contains("valor") || joined.contains("value") || joined.contains("amount"))
        {
            header_row_index = idx;
            break;
        }
    }
    let header = rows[header_row_index]
        .iter()
        .map(|cell| cell.trim().to_lowercase())
        .collect::<Vec<_>>();
    let has_header = !header.first().is_some_and(|cell| find_csv_date_cell(cell));

    let (mut date_idx, mut desc_idx, detail_idx, mut amount_idx, start) = if has_header {
        (
            header
                .iter()
                .position(|h| h.contains("data") || h.contains("date")),
            header.iter().position(|h| {
                h.contains("desc")
                    || h.contains("hist")
                    || h.contains("detalhe")
                    || h.contains("detail")
            }),
            header
                .iter()
                .position(|h| h.contains("detalhe") || h.contains("detail") || h.contains("memo")),
            header
                .iter()
                .position(|h| h.contains("valor") || h.contains("amount") || h.contains("value")),
            header_row_index + 1,
        )
    } else {
        (Some(0), Some(1), None, Some(2), 0)
    };

    if date_idx.is_none() || amount_idx.is_none() {
        let sample = rows.get(start).or_else(|| rows.get(1));
        if let Some(sample_row) = sample {
            for (i, cell) in sample_row.iter().enumerate() {
                if date_idx.is_none() && find_csv_date_cell(cell) {
                    date_idx = Some(i);
                }
                if amount_idx.is_none() && parse_csv_amount(cell).is_ok() {
                    amount_idx = Some(i);
                }
            }
        }
        if date_idx.is_none() {
            date_idx = Some(0);
        }
        if amount_idx.is_none() {
            amount_idx = Some(if rows[0].len() >= 5 { 3 } else { 2 });
        }
        if desc_idx.is_none() {
            desc_idx = Some(if amount_idx != Some(1) { 1 } else { 0 });
        }
    }
    let (Some(date_idx), Some(amount_idx)) = (date_idx, amount_idx) else {
        return Err("colunas de data/valor não encontradas no CSV".into());
    };

    let mut result = Vec::new();
    for raw in rows.iter().skip(start) {
        if raw.len() <= std::cmp::max(date_idx, amount_idx) {
            continue;
        }
        let date_text = raw[date_idx].trim();
        if date_text.is_empty() {
            continue;
        }
        let Ok(date_iso) = parse_csv_date(date_text) else {
            continue;
        };
        let Ok(amount) = parse_csv_amount(&raw[amount_idx]) else {
            continue;
        };
        if amount == 0 {
            continue;
        }
        let mut description = desc_idx
            .and_then(|i| raw.get(i))
            .map(|cell| cell.trim())
            .unwrap_or("")
            .to_owned();
        if let Some(detail) = detail_idx.and_then(|i| raw.get(i)).map(|c| c.trim()) {
            if !detail.is_empty() && !description.contains(detail) {
                description = format!("{description} {detail}").trim().to_owned();
            }
        }
        if description.is_empty() {
            description = "LANÇAMENTO".into();
        }
        result.push(ImportedTransaction {
            date: date_iso,
            amount,
            description: norm(&description),
            ..Default::default()
        });
    }
    if result.is_empty() {
        return Err("formato CSV não reconhecido".into());
    }
    Ok(result)
}

// ---------- despacho ----------

pub fn parse_statement(content: &str, filename: &str) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let head = content.chars().take(200).collect::<String>().to_uppercase();
    let lower_name = filename.to_lowercase();
    let first_line = content.lines().find(|line| !line.trim().is_empty());
    if head.contains("<OFX")
        || lower_name.ends_with(".ofx")
        || lower_name.ends_with(".qfx")
        || content.to_uppercase().contains("<STMTTRN>")
    {
        return parse_ofx(content);
    }
    if head.contains("!TYPE:") || lower_name.ends_with(".qif") {
        return parse_qif(content);
    }
    if lower_name.ends_with(".csv") || first_line.is_some_and(|line| line.contains(';')) {
        return parse_csv(content);
    }
    if find_date_pattern(content).is_some() {
        return parse_pasted_text(content);
    }
    Err("formato não reconhecido (esperado QIF, OFX, CSV ou texto colado)".into())
}

#[cfg(test)]
mod tests;
