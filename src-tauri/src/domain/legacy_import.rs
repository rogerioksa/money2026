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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct StatementImportOptions {
    /// "auto" | "csv" | "ofx" | "qif" | "text"
    pub format: String,
    /// "" / "auto" | ";" | "," | "\t" | "|"
    pub delimiter: String,
    /// "" / "auto" | padrão com DD, MM e AAAA/YYYY (ex.: DD/MM/AAAA, MM/AAAA)
    pub date_format: String,
    /// "" / "auto" | "," | "."
    pub decimal: String,
    /// Colunas 0-based. None = automático/cabeçalho.
    pub date_column: Option<usize>,
    pub description_column: Option<usize>,
    pub amount_column: Option<usize>,
    pub type_column: Option<usize>,
    /// Some(true)=primeira linha (ou cabeçalho reconhecido) é cabeçalho.
    pub has_header: Option<bool>,
    /// Inverte o sinal quando não há coluna de tipo reconhecida.
    pub invert_sign: bool,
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
/// `(Decimal(text) * 100).to_integral_value(HALF_EVEN)` do legado).
fn decimal_to_cents(text: &str) -> Result<i64, String> {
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
            let round_up = third > 5 || (third == 5 && (rest_nonzero || cents % 2 != 0));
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

// ---------- opções de texto/CSV: dinheiro, datas e delimitadores ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecimalHint {
    Auto,
    Comma,
    Dot,
}

fn parse_decimal_hint(value: &str) -> Result<DecimalHint, String> {
    match value.trim() {
        "" | "auto" => Ok(DecimalHint::Auto),
        "," => Ok(DecimalHint::Comma),
        "." => Ok(DecimalHint::Dot),
        _ => Err("Separador decimal inválido. Use vírgula ou ponto.".into()),
    }
}

fn parse_delimiter_option(value: &str) -> Result<Option<char>, String> {
    if value == "\t" || value == "\\t" || value.eq_ignore_ascii_case("tab") {
        return Ok(Some('\t'));
    }
    match value.trim() {
        "" | "auto" => Ok(None),
        ";" => Ok(Some(';')),
        "," => Ok(Some(',')),
        "|" => Ok(Some('|')),
        other => Err(format!(
            "Separador inválido: {other:?}. Use ponto e vírgula, vírgula, tabulação ou |."
        )),
    }
}

fn valid_grouping(part: &str, sep: char) -> bool {
    if !part.contains(sep) {
        return !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    }
    let groups: Vec<&str> = part.split(sep).collect();
    !groups[0].is_empty()
        && groups[0].len() <= 3
        && groups[0].bytes().all(|b| b.is_ascii_digit())
        && groups[1..]
            .iter()
            .all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
}

/// Normaliza um número textual para `dígitos[.fração]` sem usar float.
fn normalize_number(raw: &str, hint: DecimalHint) -> Result<String, String> {
    if raw.is_empty()
        || !raw
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
    {
        return Err(format!("valor monetário inválido: {raw:?}"));
    }
    if raw.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(raw.to_owned());
    }
    let dots = raw.matches('.').count();
    let commas = raw.matches(',').count();
    let decimal_char: Option<char> = match hint {
        DecimalHint::Comma => Some(','),
        DecimalHint::Dot => Some('.'),
        DecimalHint::Auto => {
            if dots > 0 && commas > 0 {
                let last_dot = raw.rfind('.').unwrap_or(0);
                let last_comma = raw.rfind(',').unwrap_or(0);
                Some(if last_comma > last_dot { ',' } else { '.' })
            } else if commas > 0 {
                if commas > 1 {
                    None
                } else {
                    let mut parts = raw.split(',');
                    let before = parts.next().unwrap_or("");
                    let after = parts.next().unwrap_or("");
                    if after.len() == 3 && !before.starts_with('0') && before.len() <= 3 {
                        None
                    } else {
                        Some(',')
                    }
                }
            } else if dots > 0 {
                if dots > 1 {
                    None
                } else {
                    let mut parts = raw.split('.');
                    let before = parts.next().unwrap_or("");
                    let after = parts.next().unwrap_or("");
                    if after.len() == 3 && !before.is_empty() && before != "0" && before.len() <= 3
                    {
                        None
                    } else {
                        Some('.')
                    }
                }
            } else {
                None
            }
        }
    };
    if let Some(dec) = decimal_char {
        if raw.matches(dec).count() > 1 {
            return Err(format!("valor monetário inválido: {raw:?}"));
        }
        let group = if dec == ',' { '.' } else { ',' };
        let mut parts = raw.split(dec);
        let integer_raw = parts.next().unwrap_or("");
        let fraction = parts.next().unwrap_or("");
        if parts.next().is_some()
            || !valid_grouping(integer_raw, group)
            || !fraction.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(format!("valor monetário inválido: {raw:?}"));
        }
        let integer = integer_raw.replace(group, "");
        if fraction.is_empty() {
            return Ok(integer);
        }
        return Ok(format!("{integer}.{fraction}"));
    }
    if dots > 0 && commas > 0 {
        return Err(format!("valor monetário inválido: {raw:?}"));
    }
    let sep = if dots > 0 { '.' } else { ',' };
    if !valid_grouping(raw, sep) {
        return Err(format!("valor monetário inválido: {raw:?}"));
    }
    Ok(raw.split(sep).collect::<Vec<_>>().concat())
}

fn parse_money_text(text: &str, hint: DecimalHint) -> Result<i64, String> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut cleaned = String::new();
    let mut i = 0;
    while i < chars.len() {
        if (chars[i] == 'R' || chars[i] == 'r') && i + 1 < chars.len() && chars[i + 1] == '$' {
            i += 2;
            continue;
        }
        cleaned.push(chars[i]);
        i += 1;
    }
    if cleaned.is_empty() {
        return Err(format!("valor monetário inválido: {text:?}"));
    }
    let mut negative = false;
    if cleaned.starts_with('(') && cleaned.ends_with(')') {
        negative = true;
        cleaned = cleaned[1..cleaned.len() - 1].to_owned();
    } else if cleaned.contains('(') || cleaned.contains(')') {
        return Err(format!("valor monetário inválido: {text:?}"));
    }
    if let Some(rest) = cleaned.strip_prefix('-') {
        negative = true;
        cleaned = rest.to_owned();
    } else if let Some(rest) = cleaned.strip_prefix('+') {
        cleaned = rest.to_owned();
    }
    if let Some(rest) = cleaned.strip_suffix('-') {
        negative = true;
        cleaned = rest.to_owned();
    }
    if cleaned.is_empty() {
        return Err(format!("valor monetário inválido: {text:?}"));
    }
    let normalized = normalize_number(&cleaned, hint)?;
    let cents =
        decimal_to_cents(&normalized).map_err(|_| format!("valor monetário inválido: {text:?}"))?;
    Ok(if negative { -cents } else { cents })
}

#[derive(Clone, Debug)]
enum DateField {
    Day,
    Month,
    Year,
}

#[derive(Clone, Debug)]
enum PatternItem {
    Field {
        field: DateField,
        width: usize,
        max_width: usize,
    },
    Sep,
}

fn is_date_sep(byte: u8) -> bool {
    byte == b'/' || byte == b'.' || byte == b'-'
}

fn compile_date_format(format: &str) -> Result<Option<Vec<PatternItem>>, String> {
    let trimmed = format.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    let upper = trimmed
        .to_uppercase()
        .replace("AAAA", "YYYY")
        .replace("AA", "YY");
    let bytes = upper.as_bytes();
    let mut items = Vec::new();
    let mut has_month = false;
    let mut has_year = false;
    let mut i = 0;
    while i < bytes.len() {
        let rest = &upper[i..];
        let token = if rest.starts_with("YYYY") {
            Some((DateField::Year, 4, 4, 4))
        } else if rest.starts_with("YY") {
            Some((DateField::Year, 2, 2, 2))
        } else if rest.starts_with("MM") {
            Some((DateField::Month, 2, 2, 2))
        } else if rest.starts_with('M') {
            Some((DateField::Month, 1, 2, 1))
        } else if rest.starts_with("DD") {
            Some((DateField::Day, 2, 2, 2))
        } else if rest.starts_with('D') {
            Some((DateField::Day, 1, 2, 1))
        } else {
            None
        };
        if let Some((field, width, max_width, consumed)) = token {
            if matches!(field, DateField::Month) {
                has_month = true;
            }
            if matches!(field, DateField::Year) {
                has_year = true;
            }
            items.push(PatternItem::Field {
                field,
                width,
                max_width,
            });
            i += consumed;
        } else {
            let ch = rest.chars().next().unwrap_or('\0');
            if ch.is_ascii_alphabetic() {
                return Err(format!(
                    "Formato de data inválido: {format:?}. Use DD, MM e AAAA (ex.: DD/MM/AAAA)."
                ));
            }
            if !matches!(items.last(), Some(PatternItem::Sep)) {
                items.push(PatternItem::Sep);
            }
            i += ch.len_utf8();
        }
    }
    if !has_month || !has_year {
        return Err(format!(
            "Formato de data inválido: {format:?}. Informe mês e ano (ex.: DD/MM/AAAA)."
        ));
    }
    Ok(Some(items))
}

fn digits_end(bytes: &[u8], start: usize, max: usize) -> usize {
    let mut end = start;
    while end < bytes.len() && end - start < max && bytes[end].is_ascii_digit() {
        end += 1;
    }
    end
}

fn match_date_at(line: &str, start: usize, items: &[PatternItem]) -> Option<(usize, String)> {
    let bytes = line.as_bytes();
    if start > 0 && bytes[start - 1].is_ascii_digit() {
        return None;
    }
    let mut pos = start;
    let mut day: Option<u32> = None;
    let mut month: Option<u32> = None;
    let mut year: Option<u32> = None;
    let mut year_two_digits = false;
    for (idx, item) in items.iter().enumerate() {
        match item {
            PatternItem::Sep => {
                let sep_start = pos;
                while pos < bytes.len()
                    && (is_date_sep(bytes[pos]) || bytes[pos].is_ascii_whitespace())
                {
                    pos += 1;
                }
                if pos == sep_start {
                    return None;
                }
            }
            PatternItem::Field {
                field,
                width,
                max_width,
            } => {
                let next_is_sep = matches!(items.get(idx + 1), Some(PatternItem::Sep));
                let is_last = idx + 1 == items.len();
                let limit = if next_is_sep || is_last {
                    *max_width
                } else {
                    *width
                };
                let end = digits_end(bytes, pos, limit);
                let count = end - pos;
                if count == 0 {
                    return None;
                }
                if matches!(field, DateField::Year) && count != *width {
                    return None;
                }
                if !next_is_sep && !is_last && count != *width {
                    return None;
                }
                if is_last && end < bytes.len() && bytes[end].is_ascii_digit() {
                    return None;
                }
                let value: u32 = line[pos..end].parse().ok()?;
                match field {
                    DateField::Day => day = Some(value),
                    DateField::Month => month = Some(value),
                    DateField::Year => {
                        year = Some(value);
                        year_two_digits = *width == 2;
                    }
                }
                pos = end;
            }
        }
    }
    let month = month?;
    let raw_year = year?;
    let year = if year_two_digits {
        if raw_year > 50 {
            1900 + raw_year
        } else {
            2000 + raw_year
        }
    } else {
        raw_year
    };
    let day = day.unwrap_or(1);
    let iso = format!("{year:04}-{month:02}-{day:02}");
    validate_iso_date(&iso).ok().map(|iso| (pos, iso))
}

fn find_auto_date(text: &str) -> Option<(usize, usize, String)> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() || (i > 0 && bytes[i - 1].is_ascii_digit()) {
            i += 1;
            continue;
        }
        if i + 10 <= bytes.len()
            && bytes[i..i + 4].iter().all(u8::is_ascii_digit)
            && bytes[i + 4] == b'-'
            && bytes[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && bytes[i + 7] == b'-'
            && bytes[i + 8..i + 10].iter().all(u8::is_ascii_digit)
            && (i + 10 == bytes.len() || !bytes[i + 10].is_ascii_digit())
        {
            if let Ok(iso) = validate_iso_date(&text[i..i + 10]) {
                return Some((i, i + 10, iso));
            }
        }
        let d_end = digits_end(bytes, i, 2);
        if d_end > i && d_end < bytes.len() && is_date_sep(bytes[d_end]) {
            let m_start = d_end + 1;
            let m_end = digits_end(bytes, m_start, 2);
            if m_end > m_start && m_end < bytes.len() && is_date_sep(bytes[m_end]) {
                let y_start = m_end + 1;
                let y_end = digits_end(bytes, y_start, 4);
                let y_len = y_end - y_start;
                if (y_len == 2 || y_len == 4)
                    && (y_end == bytes.len() || !bytes[y_end].is_ascii_digit())
                {
                    if let (Ok(first), Ok(second), Ok(raw_year)) = (
                        text[i..d_end].parse::<u32>(),
                        text[m_start..m_end].parse::<u32>(),
                        text[y_start..y_end].parse::<u32>(),
                    ) {
                        let mut day = first;
                        let mut month = second;
                        if !(1..=12).contains(&month) {
                            std::mem::swap(&mut day, &mut month);
                        }
                        let year = if y_len == 2 {
                            if raw_year > 50 {
                                1900 + raw_year
                            } else {
                                2000 + raw_year
                            }
                        } else {
                            raw_year
                        };
                        let iso = format!("{year:04}-{month:02}-{day:02}");
                        if let Ok(valid) = validate_iso_date(&iso) {
                            return Some((i, y_end, valid));
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_date_with_spec(text: &str, spec: Option<&[PatternItem]>) -> Result<String, String> {
    let value = text.trim();
    if let Some(items) = spec {
        let bytes = value.as_bytes();
        for (i, byte) in bytes.iter().enumerate() {
            if byte.is_ascii_digit() {
                if let Some((_, iso)) = match_date_at(value, i, items) {
                    return Ok(iso);
                }
            }
        }
        Err(format!("data inválida para o formato informado: {text:?}"))
    } else {
        find_auto_date(value)
            .map(|(_, _, iso)| iso)
            .ok_or_else(|| format!("data inválida: {text:?}"))
    }
}

fn detect_delimiter(content: &str, candidates: &[char]) -> Option<char> {
    for line in content.trim_start_matches('\u{feff}').lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut counts = vec![0usize; candidates.len()];
        let mut quoted = false;
        for ch in line.chars() {
            if ch == '"' {
                quoted = !quoted;
            } else if !quoted {
                if let Some(idx) = candidates.iter().position(|c| *c == ch) {
                    counts[idx] += 1;
                }
            }
        }
        let mut best = 0;
        let mut best_count = 0;
        for (idx, count) in counts.into_iter().enumerate() {
            if count > best_count {
                best = idx;
                best_count = count;
            }
        }
        if best_count > 0 {
            return Some(candidates[best]);
        }
    }
    None
}

fn type_direction(cell: &str) -> Option<i64> {
    let value = cell.trim().to_lowercase();
    if value.is_empty() {
        return None;
    }
    let debit = value == "d"
        || value == "db"
        || value == "dr"
        || value == "debito"
        || value == "débito"
        || value == "saida"
        || value == "saída"
        || value == "despesa"
        || value == "expense"
        || value == "exp"
        || value.contains("debit")
        || value.contains("débit");
    if debit {
        return Some(-1);
    }
    let credit = value == "c"
        || value == "cr"
        || value == "credito"
        || value == "crédito"
        || value == "entrada"
        || value == "receita"
        || value == "income"
        || value.contains("credit")
        || value.contains("crédit");
    credit.then_some(1)
}

#[derive(Clone, Copy, Debug)]
struct AmountToken {
    start: usize,
    end: usize,
    amount: i64,
    strong: bool,
}

fn parse_amount_token_at(text: &str, start: usize, hint: DecimalHint) -> Option<AmountToken> {
    let bytes = text.as_bytes();
    if start >= bytes.len() {
        return None;
    }
    let first = bytes[start];
    if first.is_ascii_digit()
        && start > 0
        && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_')
    {
        return None;
    }
    let mut pos = start;
    let mut negative = false;
    let mut strong = false;
    let mut paren = false;
    if bytes[pos] == b'(' {
        paren = true;
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
    }
    if pos < bytes.len() && (bytes[pos] == b'-' || bytes[pos] == b'+') {
        negative = bytes[pos] == b'-';
        strong = true;
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
    }
    if pos + 1 < bytes.len() && (bytes[pos] == b'R' || bytes[pos] == b'r') && bytes[pos + 1] == b'$'
    {
        strong = true;
        pos += 2;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
    }
    if pos < bytes.len() && (bytes[pos] == b'-' || bytes[pos] == b'+') {
        negative = bytes[pos] == b'-';
        strong = true;
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
    }
    if pos >= bytes.len() || !bytes[pos].is_ascii_digit() {
        return None;
    }
    let number_start = pos;
    while pos < bytes.len() {
        let c = bytes[pos];
        if c.is_ascii_digit()
            || ((c == b'.' || c == b',')
                && pos + 1 < bytes.len()
                && bytes[pos + 1].is_ascii_digit())
        {
            pos += 1;
        } else {
            break;
        }
    }
    let number_text = &text[number_start..pos];
    if number_text.contains('.') || number_text.contains(',') {
        strong = true;
    }
    if paren {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos < bytes.len() && bytes[pos] == b')' {
            pos += 1;
        } else {
            return None;
        }
        negative = true;
        strong = true;
    } else if pos < bytes.len() && bytes[pos] == b')' {
        return None;
    }
    if pos < bytes.len() && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
        return None;
    }
    let cents = parse_money_text(number_text, hint).ok()?;
    let amount = if negative { -cents } else { cents };
    Some(AmountToken {
        start,
        end: pos,
        amount,
        strong,
    })
}

fn find_amount_in_text(body: &str, hint: DecimalHint) -> Option<AmountToken> {
    let bytes = body.as_bytes();
    let mut strong = None;
    let mut plain: Option<AmountToken> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let could_start = c.is_ascii_digit()
            || c == b'-'
            || c == b'+'
            || c == b'('
            || ((c == b'R' || c == b'r') && i + 1 < bytes.len() && bytes[i + 1] == b'$');
        if could_start {
            if let Some(token) = parse_amount_token_at(body, i, hint) {
                if token.strong {
                    if strong.is_none() {
                        strong = Some(token);
                    }
                } else {
                    plain = Some(token);
                }
                i = token.end.max(i + 1);
                continue;
            }
        }
        i += 1;
    }
    strong.or(plain)
}

fn strip_leading_amount(text: &str, hint: DecimalHint) -> &str {
    if let Some(token) = parse_amount_token_at(text, 0, hint) {
        if token.strong {
            return text[token.end..].trim_start();
        }
    }
    text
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
    decimal_to_cents(&cleaned).map_err(|_| format!("valor QIF inválido: {text:?}"))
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
    let amount = parse_qif_amount(current.get(&'T').map(String::as_str).unwrap_or(""))?;
    if amount == 0 {
        current.clear();
        return Ok(());
    }
    result.push(ImportedTransaction {
        date: parse_qif_date(current.get(&'D').map(String::as_str).unwrap_or(""))?,
        amount,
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
    parse_money_text(text, DecimalHint::Auto).map_err(|_| format!("valor OFX inválido: {text:?}"))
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
        let amount = ofx_amount(amount_raw)?;
        if amount == 0 {
            continue;
        }
        transactions.push(ImportedTransaction {
            date: ofx_date(posted)?,
            amount,
            description,
            memo: String::new(),
            external_id: norm(ofx_field(block, "FITID").unwrap_or("")),
            raw_category: String::new(),
        });
    }
    Ok(transactions)
}

// ---------- texto colado / texto livre ----------

fn is_pasted_header_line(lower: &str) -> bool {
    lower.starts_with("data")
        || lower.starts_with("descrição")
        || lower.starts_with("descricao")
        || lower.starts_with("valor")
        || lower.starts_with("saldo")
}

fn parse_freeform_text(
    content: &str,
    opts: &StatementImportOptions,
) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let spec = compile_date_format(&opts.date_format)?;
    let decimal = parse_decimal_hint(&opts.decimal)?;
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
        let Some((_, date_end, date)) = find_date_with_spec(&line, spec.as_deref()) else {
            continue;
        };
        let body = line[date_end..].trim();
        if body.is_empty() {
            continue;
        }
        let Some(token) = find_amount_in_text(body, decimal) else {
            continue;
        };
        let mut description = norm(body[..token.start].trim());
        let after_text = strip_leading_amount(body[token.end..].trim_start(), decimal);
        let after = norm(after_text.trim());
        if description.is_empty() {
            description = after;
        } else if !after.is_empty() && !description.contains(&after) {
            description = norm(&format!("{description} {after}"));
        }
        if description.is_empty() {
            continue;
        }
        let mut amount = token.amount;
        if opts.invert_sign {
            amount = -amount;
        }
        if amount == 0 {
            continue;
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

fn find_date_with_spec(line: &str, spec: Option<&[PatternItem]>) -> Option<(usize, usize, String)> {
    match spec {
        None => find_auto_date(line),
        Some(items) => {
            let bytes = line.as_bytes();
            for (i, byte) in bytes.iter().enumerate() {
                if byte.is_ascii_digit() {
                    if let Some((end, iso)) = match_date_at(line, i, items) {
                        return Some((i, end, iso));
                    }
                }
            }
            None
        }
    }
}

pub fn parse_pasted_text(content: &str) -> Result<Vec<ImportedTransaction>, String> {
    parse_freeform_text(content, &StatementImportOptions::default())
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

fn header_cell(cell: &str) -> String {
    cell.trim().to_lowercase()
}

fn is_date_header(cell: &str) -> bool {
    let h = header_cell(cell);
    h.contains("data") || h.contains("date") || h == "dt" || h == "dia"
}

fn is_amount_header(cell: &str) -> bool {
    let h = header_cell(cell);
    h.contains("valor")
        || h.contains("value")
        || h.contains("amount")
        || h.contains("montante")
        || h.contains("quantia")
        || h == "vlr"
}

fn is_description_header(cell: &str) -> bool {
    let h = header_cell(cell);
    h.contains("desc")
        || h.contains("hist")
        || h.contains("detalhe")
        || h.contains("detail")
        || h.contains("lanç")
        || h.contains("lanc")
        || h.contains("estabelec")
        || h.contains("títul")
        || h.contains("titul")
        || h.contains("memo")
        || h.contains("nome")
        || h.contains("razão")
        || h.contains("razao")
        || h.contains("merchant")
}

fn is_detail_header(cell: &str) -> bool {
    let h = header_cell(cell);
    h.contains("detalhe") || h.contains("detail") || h.contains("memo")
}

fn is_type_header(cell: &str) -> bool {
    let h = header_cell(cell);
    h == "tipo" || h == "type" || h.contains("natureza") || h == "d/c" || h == "dc"
}

fn is_balance_header(cell: &str) -> bool {
    let h = header_cell(cell);
    h == "saldo" || h == "balance" || h.contains("saldo") || h.contains("balance") || h == "total"
}

fn find_header_row(rows: &[Vec<String>]) -> Option<usize> {
    for (idx, row) in rows.iter().enumerate().take(20) {
        if row
            .iter()
            .any(|cell| parse_date_with_spec(cell, None).is_ok())
        {
            continue;
        }
        let has_date = row.iter().any(|c| is_date_header(c));
        let has_amount = row.iter().any(|c| is_amount_header(c));
        let has_desc = row.iter().any(|c| is_description_header(c));
        let has_type = row.iter().any(|c| is_type_header(c));
        if (has_date && (has_amount || has_desc))
            || (has_desc && has_amount)
            || (has_type && (has_date || has_amount))
        {
            return Some(idx);
        }
    }
    None
}

fn parse_tabular(
    content: &str,
    opts: &StatementImportOptions,
    delimiter: char,
    kind: &str,
) -> Result<Vec<ImportedTransaction>, String> {
    let rows = csv_rows(content, delimiter);
    if rows.is_empty() {
        return Err(format!("conteúdo {kind} vazio"));
    }
    let date_spec = compile_date_format(&opts.date_format)?;
    let decimal = parse_decimal_hint(&opts.decimal)?;
    let header_found = find_header_row(&rows);
    let (has_header, header_idx) = match opts.has_header {
        Some(false) => (false, 0),
        Some(true) => (true, header_found.unwrap_or(0)),
        None => (header_found.is_some(), header_found.unwrap_or(0)),
    };
    let start = if has_header { header_idx + 1 } else { 0 };
    let header = has_header.then(|| &rows[header_idx]);

    let mut date_idx = header.and_then(|row| row.iter().position(|c| is_date_header(c)));
    let mut amount_idx = header.and_then(|row| row.iter().position(|c| is_amount_header(c)));
    let mut desc_idx = header.and_then(|row| row.iter().position(|c| is_description_header(c)));
    let mut detail_idx = header.and_then(|row| row.iter().position(|c| is_detail_header(c)));
    let mut type_idx = header.and_then(|row| row.iter().position(|c| is_type_header(c)));

    if let Some(column) = opts.date_column {
        date_idx = Some(column);
    }
    if let Some(column) = opts.amount_column {
        amount_idx = Some(column);
    }
    if let Some(column) = opts.description_column {
        desc_idx = Some(column);
    }
    if let Some(column) = opts.type_column {
        type_idx = Some(column);
    }

    if date_idx.is_none() || amount_idx.is_none() {
        if let Some(sample) = rows.get(start).or_else(|| rows.get(start + 1)) {
            for (i, cell) in sample.iter().enumerate() {
                if date_idx.is_none() && parse_date_with_spec(cell, date_spec.as_deref()).is_ok() {
                    date_idx = Some(i);
                }
                if amount_idx.is_none() && parse_money_text(cell, decimal).is_ok() {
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
    }
    let (date_idx, amount_idx) = (date_idx.unwrap_or(0), amount_idx.unwrap_or(2));
    if desc_idx.is_none() {
        let header_cols = header.cloned().unwrap_or_default();
        let max_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        desc_idx = (0..max_cols).find(|i| {
            *i != date_idx
                && *i != amount_idx
                && Some(*i) != type_idx
                && !header_cols
                    .get(*i)
                    .is_some_and(|cell| is_balance_header(cell))
        });
    }
    if detail_idx == desc_idx {
        detail_idx = None;
    }

    let mut result = Vec::new();
    for raw in rows.iter().skip(start) {
        if raw.len() <= std::cmp::max(date_idx, amount_idx) {
            continue;
        }
        let date_text = raw[date_idx].trim();
        if date_text.is_empty() {
            continue;
        }
        let Ok(date_iso) = parse_date_with_spec(date_text, date_spec.as_deref()) else {
            continue;
        };
        let Ok(raw_amount) = parse_money_text(&raw[amount_idx], decimal) else {
            continue;
        };
        if raw_amount == 0 {
            continue;
        }
        let mut amount = raw_amount;
        let direction = type_idx
            .and_then(|i| raw.get(i))
            .and_then(|cell| type_direction(cell));
        if let Some(dir) = direction {
            amount = amount.abs() * dir;
        } else if opts.invert_sign {
            amount = -amount;
        }
        if amount == 0 {
            continue;
        }
        let mut description = desc_idx
            .and_then(|i| raw.get(i))
            .map(|cell| cell.trim())
            .unwrap_or("")
            .to_owned();
        if let Some(detail) = detail_idx.and_then(|i| raw.get(i)).map(|cell| cell.trim()) {
            if !detail.is_empty() && !description.contains(detail) {
                if description.is_empty() {
                    description = detail.to_owned();
                } else {
                    description = format!("{description} {detail}");
                }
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
        return Err(format!("formato {kind} não reconhecido"));
    }
    Ok(result)
}

fn parse_csv_with_options(
    content: &str,
    opts: &StatementImportOptions,
) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let explicit = parse_delimiter_option(&opts.delimiter)?;
    let delimiter = explicit
        .or_else(|| detect_delimiter(content, &[';', ',', '\t', '|']))
        .unwrap_or(';');
    parse_tabular(content, opts, delimiter, "CSV")
}

pub fn parse_csv(content: &str) -> Result<Vec<ImportedTransaction>, String> {
    parse_csv_with_options(content, &StatementImportOptions::default())
}

fn parse_text_with_options(
    content: &str,
    opts: &StatementImportOptions,
) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let explicit = parse_delimiter_option(&opts.delimiter)?;
    let has_columns = opts.date_column.is_some()
        || opts.description_column.is_some()
        || opts.amount_column.is_some()
        || opts.type_column.is_some();
    if let Some(delimiter) = explicit {
        return parse_tabular(content, opts, delimiter, "texto");
    }
    if let Some(delimiter) = detect_delimiter(content, &[';', '\t', '|']) {
        return parse_tabular(content, opts, delimiter, "texto");
    }
    if has_columns {
        return parse_tabular(content, opts, ';', "texto");
    }
    parse_freeform_text(content, opts)
}

// ---------- despacho ----------

fn normalize_statement_format(format: &str) -> Result<&'static str, String> {
    match format.trim().to_lowercase().as_str() {
        "" | "auto" | "automático" | "automatico" => Ok("auto"),
        "csv" => Ok("csv"),
        "ofx" | "qfx" => Ok("ofx"),
        "qif" => Ok("qif"),
        "text" | "txt" | "texto" => Ok("text"),
        _ => Err(format!(
            "Formato inválido: {format:?}. Use automático, texto, CSV, OFX ou QIF."
        )),
    }
}

pub fn parse_statement_with_options(
    content: &str,
    filename: &str,
    options: &StatementImportOptions,
) -> Result<Vec<ImportedTransaction>, String> {
    check_size(content)?;
    let format = normalize_statement_format(&options.format)?;
    match format {
        "text" => return parse_text_with_options(content, options),
        "csv" => return parse_csv_with_options(content, options),
        "ofx" => return parse_ofx(content),
        "qif" => return parse_qif(content),
        _ => {}
    }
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
    if lower_name.ends_with(".csv") {
        return parse_csv_with_options(content, options);
    }
    let has_columns = options.date_column.is_some()
        || options.description_column.is_some()
        || options.amount_column.is_some()
        || options.type_column.is_some();
    if parse_delimiter_option(&options.delimiter)?.is_some() || has_columns {
        return parse_text_with_options(content, options);
    }
    if first_line
        .is_some_and(|line| line.contains(';') || line.contains('\t') || line.contains('|'))
    {
        return parse_text_with_options(content, options);
    }
    parse_freeform_text(content, options)
        .map_err(|_| "formato não reconhecido (esperado QIF, OFX, CSV ou texto colado)".into())
}

pub fn parse_statement(content: &str, filename: &str) -> Result<Vec<ImportedTransaction>, String> {
    parse_statement_with_options(content, filename, &StatementImportOptions::default())
}

#[cfg(test)]
mod tests;
