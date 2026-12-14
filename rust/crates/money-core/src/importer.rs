//! Importação de extratos (OFX, QIF, CSV e texto colado) — paridade com
//! `money99.services.importer` (Python), sem dependências externas.
//!
//! `amount` é assinado em centavos do ponto de vista da conta importada.

use crate::date::IsoDate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedTransaction {
    pub date: IsoDate,
    /// Centavos assinados.
    pub amount: i64,
    pub description: String,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub raw_category: String,
}

type ParseResult<T> = Result<T, String>;

fn norm(value: &str) -> String {
    value.trim().to_uppercase()
}

/// Decimal textual (`-1234.56`) para centavos, truncando além de 2 casas.
fn decimal_to_cents(text: &str) -> Option<i64> {
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let negative = cleaned.starts_with('-');
    let body = cleaned.trim_start_matches(['-', '+']);
    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    if body.matches('.').count() > 1
        || !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
        || (int_part.is_empty() && frac_part.is_empty())
    {
        return None;
    }
    let int_value: i64 = if int_part.is_empty() {
        0
    } else {
        int_part.parse().ok()?
    };
    let mut frac_cents: i64 = 0;
    let mut digits_iter = frac_part.chars();
    if let Some(d1) = digits_iter.next() {
        frac_cents += d1.to_digit(10)? as i64 * 10;
    }
    if let Some(d2) = digits_iter.next() {
        frac_cents += d2.to_digit(10)? as i64;
    }
    let cents = int_value.checked_mul(100)?.checked_add(frac_cents)?;
    Some(if negative { -cents } else { cents })
}

fn make_date(year: i32, month: u32, day: u32) -> ParseResult<IsoDate> {
    IsoDate::new(year, month, day).map_err(|e| e.to_string())
}

fn two_digit_year(year: &str) -> i32 {
    let value: i32 = year.parse().unwrap_or(0);
    if year.len() == 2 {
        if value > 50 {
            1900 + value
        } else {
            2000 + value
        }
    } else {
        value
    }
}

/// Localiza um padrão de data `99<sep>99<sep>9999` e devolve (início, fim, partes).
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
            let parts: Vec<String> = raw.split(['/', '.', '-']).map(|s| s.to_string()).collect();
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

fn contains_date_pattern(text: &str) -> bool {
    find_date_pattern(text).is_some()
}

// ---------- QIF ----------

fn parse_qif_date(text: &str) -> ParseResult<IsoDate> {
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
    let parse_num = |s: &str| {
        s.parse::<i64>()
            .map_err(|_| format!("data QIF inválida: {text:?}"))
    };
    let a = parse_num(parts[0])?;
    let b = parse_num(parts[1])?;
    let c = parse_num(parts[2])?;
    let (year, month, day) = if parts[0].len() == 4 {
        (a as i32, b as u32, c as u32)
    } else if a > 12 && b <= 12 {
        (two_digit_year(parts[2]), b as u32, a as u32)
    } else {
        (two_digit_year(parts[2]), a as u32, b as u32)
    };
    make_date(year, month, day)
}

fn parse_qif_amount(text: &str) -> ParseResult<i64> {
    let cleaned: String = text.chars().filter(|c| *c != '$' && *c != ',').collect();
    if cleaned.trim().is_empty() {
        return Err("valor QIF vazio".to_string());
    }
    decimal_to_cents(&cleaned).ok_or_else(|| format!("valor QIF inválido: {text:?}"))
}

pub fn parse_qif(content: &str) -> ParseResult<Vec<ImportedTransaction>> {
    let mut result = Vec::new();
    let mut current: std::collections::HashMap<char, String> = std::collections::HashMap::new();

    fn flush(
        current: &mut std::collections::HashMap<char, String>,
        out: &mut Vec<ImportedTransaction>,
    ) -> ParseResult<()> {
        if current.is_empty() {
            return Ok(());
        }
        if !(current.contains_key(&'D') && current.contains_key(&'T')) {
            current.clear();
            return Ok(());
        }
        let mut description = norm(current.get(&'P').map(|s| s.as_str()).unwrap_or(""));
        let memo = norm(current.get(&'M').map(|s| s.as_str()).unwrap_or(""));
        if !memo.is_empty() && !description.is_empty() && !description.contains(&memo) {
            description = format!("{description} {memo}");
        } else if !memo.is_empty() && description.is_empty() {
            description = memo;
        }
        out.push(ImportedTransaction {
            date: parse_qif_date(&current[&'D'])?,
            amount: parse_qif_amount(&current[&'T'])?,
            description,
            external_id: norm(current.get(&'N').map(|s| s.as_str()).unwrap_or("")),
            raw_category: norm(current.get(&'L').map(|s| s.as_str()).unwrap_or("")),
        });
        current.clear();
        Ok(())
    }

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            continue;
        }
        if line.starts_with('!') {
            flush(&mut current, &mut result)?;
            continue;
        }
        let mut chars = line.chars();
        let Some(code) = chars.next() else { continue };
        let value = chars.as_str().trim().to_string();
        if code == '^' {
            flush(&mut current, &mut result)?;
            continue;
        }
        if ['D', 'T', 'P', 'M', 'N', 'L'].contains(&code) {
            current.insert(code, value);
        }
    }
    flush(&mut current, &mut result)?;
    Ok(result)
}

// ---------- OFX ----------

fn ofx_tag_value(block: &str, block_upper: &str, tag: &str) -> Option<String> {
    let needle = format!("<{tag}>");
    let start = block_upper.find(&needle)? + needle.len();
    let rest = &block[start..];
    let end = rest.find(['<', '\n', '\r']).unwrap_or(rest.len());
    Some(rest[..end].trim().to_string())
}

fn ofx_date(text: &str) -> ParseResult<IsoDate> {
    let digits: String = text.trim().chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return Err(format!("data OFX inválida: {text:?}"));
    }
    let year: i32 = digits[0..4]
        .parse()
        .map_err(|_| "data OFX inválida".to_string())?;
    let month: u32 = digits[4..6]
        .parse()
        .map_err(|_| "data OFX inválida".to_string())?;
    let day: u32 = digits[6..8]
        .parse()
        .map_err(|_| "data OFX inválida".to_string())?;
    make_date(year, month, day)
}

pub fn parse_ofx(content: &str) -> ParseResult<Vec<ImportedTransaction>> {
    let upper = content.to_uppercase();
    let mut transactions = Vec::new();
    let mut cursor = 0usize;
    while let Some(open_rel) = upper[cursor..].find("<STMTTRN>") {
        let block_start = cursor + open_rel + "<STMTTRN>".len();
        let block_end = upper[block_start..]
            .find("</STMTTRN>")
            .map(|i| block_start + i)
            .unwrap_or(content.len());
        let block = &content[block_start..block_end];
        let block_upper = &upper[block_start..block_end];
        cursor = block_end + "</STMTTRN>".len().min(content.len() - block_end);
        let date_text = ofx_tag_value(block, block_upper, "DTPOSTED");
        let amount_text = ofx_tag_value(block, block_upper, "TRNAMT");
        let (Some(date_text), Some(amount_text)) = (date_text, amount_text) else {
            continue;
        };
        let name = norm(&ofx_tag_value(block, block_upper, "NAME").unwrap_or_default());
        let memo = norm(&ofx_tag_value(block, block_upper, "MEMO").unwrap_or_default());
        let mut description = if !name.is_empty() {
            name.clone()
        } else {
            memo.clone()
        };
        if !memo.is_empty() && !description.is_empty() && !description.contains(&memo) {
            description = format!("{description} {memo}");
        }
        let amount_clean: String = amount_text.chars().filter(|c| *c != ',').collect();
        let Some(amount) = decimal_to_cents(&amount_clean) else {
            continue;
        };
        transactions.push(ImportedTransaction {
            date: ofx_date(&date_text)?,
            amount,
            description,
            external_id: norm(&ofx_tag_value(block, block_upper, "FITID").unwrap_or_default()),
            raw_category: String::new(),
        });
    }
    Ok(transactions)
}

// ---------- texto colado ----------

fn br_money_abs_cents(text: &str) -> Option<i64> {
    // `"49,42"` / `"1.172,27"` -> centavos (sem sinal).
    let cleaned: String = text
        .trim()
        .replace("R$", "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let normalized = cleaned.replace('.', "").replace(',', ".");
    let cents = decimal_to_cents(&normalized)?;
    Some(cents.abs())
}

/// Encontra o primeiro valor monetário BR no texto: (início, fim, centavos assinados).
fn find_br_amount(text: &str) -> Option<(usize, usize, i64)> {
    let bytes = text.as_bytes();
    let mut comma = 0usize;
    while comma < bytes.len() {
        if bytes[comma] == b',' {
            // Exatamente duas casas decimais depois da vírgula.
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
                    // Inclui prefixo opcional "-" e/ou "R$" (com espaços).
                    let mut token_start = start;
                    let mut sign: i64 = 1;
                    let mut cursor = start;
                    // Recua espaços antes do número.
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

fn parse_pasted_date(raw: &str) -> ParseResult<IsoDate> {
    let parts: Vec<&str> = raw.split(['/', '.', '-']).collect();
    if parts.len() != 3 {
        return Err(format!("data do extrato inválida: {raw:?}"));
    }
    let (mut day, mut month) = (
        parts[0]
            .parse::<u32>()
            .map_err(|_| "data inválida".to_string())?,
        parts[1]
            .parse::<u32>()
            .map_err(|_| "data inválida".to_string())?,
    );
    let year: i32 = parts[2].parse().map_err(|_| "data inválida".to_string())?;
    if !(1..=12).contains(&month) {
        std::mem::swap(&mut day, &mut month);
    }
    make_date(year, month, day)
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
            // Não é prefixo de uma data completa DD/MM/AAAA.
            let after_ok = i + 5 >= bytes.len() || !bytes[i + 5].is_ascii_digit();
            let sep_after = i + 5 < bytes.len()
                && (bytes[i + 5] == b'/' || bytes[i + 5] == b'.' || bytes[i + 5] == b'-');
            if after_ok && !sep_after {
                return Some((i, i + 5));
            }
        }
        i += 1;
    }
    None
}

fn parse_short_pasted_date(raw: &str, reference_year: i32) -> Option<IsoDate> {
    let parts: Vec<&str> = raw.split(['/', '.', '-']).collect();
    if parts.len() != 2 {
        return None;
    }
    let mut day: u32 = parts[0].parse().ok()?;
    let mut month: u32 = parts[1].parse().ok()?;
    if !(1..=12).contains(&month) {
        std::mem::swap(&mut day, &mut month);
    }
    IsoDate::new(reference_year, month, day).ok()
}

fn is_pasted_noise_line(lower: &str) -> bool {
    // Cabeçalhos de tabela e rodapés/totais de fatura não são lançamentos.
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
        || lower.starts_with("com pras parceladas")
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

fn clean_pasted_description(raw: &str) -> String {
    // Remove marcador de ícone copiado junto e o separador antes do valor.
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

/// Ano usado para datas curtas (`DD/MM`) de faturas de cartão.
pub fn pasted_reference_year(content: &str, fallback_year: i32) -> i32 {
    find_date_pattern(content)
        .and_then(|(_, _, parts)| parts[2].parse::<i32>().ok())
        .unwrap_or(fallback_year)
}

pub fn parse_pasted_text_with_year(
    content: &str,
    fallback_year: i32,
) -> ParseResult<Vec<ImportedTransaction>> {
    let explicit_year = pasted_reference_year(content, fallback_year);
    let mut rows: Vec<ImportedTransaction> = Vec::new();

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

        let (date, body_start, is_short) = if let Some((s, e, _)) = full_date {
            (parse_pasted_date(&line[s..e])?, e, false)
        } else if let Some((s, e)) = short_date {
            let Some(d) = parse_short_pasted_date(&line[s..e], explicit_year) else {
                continue;
            };
            (d, e, true)
        } else {
            // Continuação da descrição em linha seguinte (fatura em 2 linhas).
            if find_br_amount(&line).is_none() {
                if let Some(last) = rows.last_mut() {
                    let cleaned = clean_pasted_description(&line);
                    if !cleaned.is_empty()
                        && !is_pasted_noise_line(&cleaned.to_lowercase())
                        && !last.description.contains(cleaned.to_uppercase().as_str())
                    {
                        last.description = format!("{} {}", last.description, cleaned)
                            .trim()
                            .to_uppercase();
                    }
                }
            }
            continue;
        };

        let body = &line[body_start..];
        let Some((a_start, a_end, amount)) = find_br_amount(body) else {
            continue;
        };

        let before = clean_pasted_description(&body[..a_start]);
        let after = clean_pasted_description(&body[a_end..]);
        if before.is_empty() && after.is_empty() {
            continue;
        }

        // Bancário: descrição antes do valor, complemento depois.
        // Fatura: valor ao final, descrição antes (parcelamento entre eles
        // é mantido no texto, ex.: "AUTO PECAS M E V LTDA 02/02").
        let mut description = if !before.is_empty() {
            before.clone()
        } else {
            after.clone()
        };
        if !before.is_empty() && !after.is_empty() {
            let mut rest = after.clone();
            if let Some((s, e, _)) = find_br_amount(&rest.clone()) {
                if s == 0 {
                    rest = clean_pasted_description(&rest[e..]);
                }
            }
            if !rest.is_empty() && !description.contains(&rest) {
                description = format!("{description} {rest}").trim().to_string();
            }
            description = compact_spaces(&description);
        }
        if description.is_empty() {
            description = "LANÇAMENTO".to_string();
        }

        // Faturas de cartão: despesas com data curta vêm sem sinal e são
        // saídas da conta/cartão importado; pagamentos já vêm negativos.
        let signed_amount = if is_short && amount > 0 {
            -amount
        } else {
            amount
        };

        rows.push(ImportedTransaction {
            date,
            amount: signed_amount,
            description: norm(&description),
            external_id: String::new(),
            raw_category: String::new(),
        });
    }

    if rows.is_empty() {
        return Err("formato de texto colado não reconhecido".to_string());
    }
    Ok(rows)
}

pub fn parse_pasted_text(content: &str) -> ParseResult<Vec<ImportedTransaction>> {
    parse_pasted_text_with_year(content, 2000)
}

// ---------- CSV ----------

fn split_csv_line(line: &str, delimiter: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            c if c == delimiter && !in_quotes => {
                fields.push(current.trim().to_string());
                current = String::new();
            }
            _ => current.push(c),
        }
    }
    fields.push(current.trim().to_string());
    fields
}

fn parse_csv_date(text: &str) -> ParseResult<IsoDate> {
    let value = text.trim();
    if value.len() >= 10 && value.as_bytes().get(4) == Some(&b'-') {
        return IsoDate::parse(&value[..10]).map_err(|e| e.to_string());
    }
    let Some((start, end, parts)) = find_date_pattern(value) else {
        // Tenta variantes com dia/mês de 1 dígito.
        let found = value
            .split(['/', '.', '-'])
            .filter(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty())
            .collect::<Vec<_>>();
        let _ = found;
        return Err(format!("data CSV inválida: {text:?}"));
    };
    let _ = (start, end);
    let (mut day, mut month) = (
        parts[0]
            .parse::<u32>()
            .map_err(|_| "data inválida".to_string())?,
        parts[1]
            .parse::<u32>()
            .map_err(|_| "data inválida".to_string())?,
    );
    if !(1..=12).contains(&month) {
        std::mem::swap(&mut day, &mut month);
    }
    make_date(two_digit_year(&parts[2]), month, day)
}

fn parse_csv_amount(text: &str) -> ParseResult<i64> {
    let cleaned: String = text
        .trim()
        .replace("R$", "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Err("valor CSV vazio".to_string());
    }
    let negative = cleaned.starts_with('-') || cleaned.starts_with('(');
    let body = cleaned
        .trim_matches(|c| c == '(' || c == ')')
        .trim_start_matches(['-', '+']);
    let normalized = if body.contains(',') {
        body.replace('.', "").replace(',', ".")
    } else {
        body.to_string()
    };
    let cents = decimal_to_cents(&normalized)
        .ok_or_else(|| format!("valor monetário inválido: {text:?}"))?;
    Ok(if negative { -cents.abs() } else { cents })
}

pub fn parse_csv(content: &str) -> ParseResult<Vec<ImportedTransaction>> {
    let content = content.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return Err("conteúdo CSV vazio".to_string());
    }
    let delimiter = if lines[0].contains(';') {
        ';'
    } else if lines[0].contains(',') {
        ','
    } else {
        ';'
    };
    let rows: Vec<Vec<String>> = lines
        .iter()
        .map(|l| split_csv_line(l, delimiter))
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .collect();
    if rows.is_empty() {
        return Err("conteúdo CSV vazio".to_string());
    }

    // Localiza a linha de cabeçalho real (pula preâmbulos).
    let mut header_idx = 0usize;
    for (idx, row) in rows.iter().enumerate() {
        let joined = row.join(" ").to_lowercase();
        if joined.contains("data")
            && (joined.contains("valor") || joined.contains("value") || joined.contains("amount"))
        {
            header_idx = idx;
            break;
        }
    }
    let header: Vec<String> = rows[header_idx]
        .iter()
        .map(|c| c.trim().to_lowercase())
        .collect();
    let first_cell = header.first().cloned().unwrap_or_default();
    let has_header = !contains_date_pattern(&first_cell)
        && !(first_cell.len() >= 8 && first_cell.as_bytes().get(4) == Some(&b'-'));

    let find_col = |needles: &[&str]| {
        header
            .iter()
            .position(|h| needles.iter().any(|n| h.contains(n)))
    };
    let (mut date_idx, desc_idx, detail_idx, mut amount_idx, start) = if has_header {
        (
            find_col(&["data", "date"]),
            find_col(&["desc", "hist", "detalhe", "detail"]),
            find_col(&["detalhe", "detail", "memo"]),
            find_col(&["valor", "amount", "value"]),
            header_idx + 1,
        )
    } else {
        (Some(0), Some(1), None, Some(2), 0)
    };

    if date_idx.is_none() || amount_idx.is_none() {
        if let Some(sample) = rows.get(start).or_else(|| rows.get(1)) {
            for (i, cell) in sample.iter().enumerate() {
                if date_idx.is_none() && contains_date_pattern(cell) {
                    date_idx = Some(i);
                }
                if amount_idx.is_none() && parse_csv_amount(cell).is_ok() {
                    amount_idx = Some(i);
                }
            }
        }
    }
    let date_idx = date_idx.unwrap_or(0);
    let amount_idx = amount_idx.unwrap_or(if rows[0].len() >= 5 { 3 } else { 2 });
    let desc_idx = desc_idx.unwrap_or(if amount_idx != 1 { 1 } else { 0 });

    let mut result = Vec::new();
    for raw in &rows[start..] {
        if raw.len() <= date_idx.max(amount_idx) {
            continue;
        }
        let date_text = raw.get(date_idx).map(|s| s.trim()).unwrap_or("");
        if date_text.is_empty() {
            continue;
        }
        let (Ok(date), Ok(amount)) = (
            parse_csv_date(date_text),
            parse_csv_amount(&raw[amount_idx]),
        ) else {
            continue;
        };
        if amount == 0 {
            continue;
        }
        let mut description = raw.get(desc_idx).cloned().unwrap_or_default();
        if let Some(di) = detail_idx {
            if let Some(detail) = raw.get(di) {
                if !detail.trim().is_empty() && !description.contains(detail.trim()) {
                    description = format!("{description} {}", detail.trim());
                }
            }
        }
        if description.trim().is_empty() {
            description = "LANÇAMENTO".to_string();
        }
        result.push(ImportedTransaction {
            date,
            amount,
            description: norm(&description),
            external_id: String::new(),
            raw_category: String::new(),
        });
    }
    if result.is_empty() {
        return Err("formato CSV não reconhecido".to_string());
    }
    Ok(result)
}

// ---------- dispatch ----------

pub fn parse_statement_with_year(
    content: &str,
    filename: &str,
    fallback_year: i32,
) -> ParseResult<Vec<ImportedTransaction>> {
    let head: String = content.chars().take(200).collect::<String>().to_uppercase();
    let lower_name = filename.to_lowercase();
    let first_line = content.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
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
    if lower_name.ends_with(".csv") || first_line.contains(';') {
        return parse_csv(content);
    }
    if contains_date_pattern(content) || find_short_date_pattern(content).is_some() {
        return parse_pasted_text_with_year(content, fallback_year);
    }
    Err("formato não reconhecido (esperado QIF, OFX, CSV ou texto colado)".to_string())
}

pub fn parse_statement(content: &str, filename: &str) -> ParseResult<Vec<ImportedTransaction>> {
    parse_statement_with_year(content, filename, 2000)
}

#[cfg(test)]
mod tests {
    use super::*;

    const QIF_SAMPLE: &str = "!Type:Bank\nD12/31'99\nT-50.00\nPMERCADO XYZ\nMMeat\nN123\n^\nD01/15/2000\nT1500.00\nPAYMENT\nLSalary\n^\n";
    const OFX_SAMPLE: &str = "OFXHEADER:100\n<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><BANKTRANLIST>\n<STMTTRN>\n<TRNTYPE>DEBIT\n<DTPOSTED>20260315120000\n<TRNAMT>-42.50\n<FITID>ABC123\n<NAME>SUPERMERCADO\n<MEMO>Compra semanal\n</STMTTRN>\n<STMTTRN>\n<TRNTYPE>CREDIT\n<DTPOSTED>20260401\n<TRNAMT>2000.00\n<FITID>XYZ789\n<NAME>SALARIO\n</STMTTRN>\n</BANKTRANLIST></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";
    const PASTE_SAMPLE: &str = "Data Descrição Valor Saldo\nQuinta, 22 de outubro de 2026\n22/10/2026 Pix enviado-R$ 49,42 R$ 800,62 Caixa Economica Feder\n20/10/2026 Pix recebido R$ 1.165,60 R$ 1.222,27 Saulo P. Lima - Me\n";

    #[test]
    fn parses_qif_like_python() {
        let txns = parse_qif(QIF_SAMPLE).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date.to_string(), "1999-12-31");
        assert_eq!(txns[0].amount, -5_000);
        assert_eq!(txns[0].description, "MERCADO XYZ MEAT");
        assert_eq!(txns[1].raw_category, "SALARY");
    }

    #[test]
    fn parses_ofx_like_python() {
        let txns = parse_ofx(OFX_SAMPLE).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date.to_string(), "2026-03-15");
        assert_eq!(txns[0].amount, -4_250);
        assert_eq!(txns[0].description, "SUPERMERCADO COMPRA SEMANAL");
        assert_eq!(txns[0].external_id, "ABC123");
        assert_eq!(txns[1].amount, 200_000);
    }

    #[test]
    fn parses_pasted_bank_text() {
        let txns = parse_pasted_text(PASTE_SAMPLE).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date.to_string(), "2026-10-22");
        assert_eq!(txns[0].amount, -4_942);
        assert_eq!(txns[0].description, "PIX ENVIADO CAIXA ECONOMICA FEDER");
        assert_eq!(txns[1].amount, 116_560);
    }

    #[test]
    fn parses_card_invoice_pasted_variants() {
        // Variante 1 (Santander): data curta, parcela NN/NN e despesas sem sinal.
        let santander = "Pagamento e Demais Créditos\n\
            Compra Data Descrição Parcela R$ US$\n\
            10/01 PAGAMENTO DE FATURA-INTERNET -1.305,12\n\
            Parcelamentos\n\
            Compra Data Descrição Parcela R$ US$\n\
            20/12 AUTO PECAS M E V LTDA 02/02 161,43\n\
            24/01 MP *JULIACARSUPERT 01/02 140,00\n\
            Despesas\n\
            Compra Data Descrição Parcela R$ US$\n\
            08/01 55 587.71 MICHELLE APA 26,00\n\
            10/01 MINI MERCADO UETI LTDA 41,43\n\
            20/01 55 587.71 MICHELLE APA 50,00\n\
            31/01 SUPERGASBRAS MACIEL 224,00\n\
            VALOR TOTAL 911,10 0,00\n";
        let txns = parse_pasted_text_with_year(santander, 2026).unwrap();
        assert_eq!(txns.len(), 7);
        assert_eq!(txns[0].date.to_string(), "2026-01-10");
        assert_eq!(txns[0].amount, -130_512);
        assert_eq!(txns[1].description, "AUTO PECAS M E V LTDA 02/02");
        assert_eq!(txns[1].amount, -16_143);
        assert_eq!(txns[2].amount, -14_000);
        assert_eq!(txns[3].amount, -2_600);
        assert_eq!(txns[6].date.to_string(), "2026-01-31");

        // Variante 2 (Itaú): descrição quebrada em duas linhas + rodapés.
        let itau = "DATA ESTABELECIMENTO VALOR EM R$\n\
            11/01 GRAN CENTRO UN 01/04 134,84\n\
            educacao CURITIBA\n\
            Lançamentos no cartão 134,84\n\
            Total dos lançamentos atuais 134,84\n\
            Compras parceladas - próximas faturas\n\
            DATA ESTABELECIMENTO VALOR EM R$\n\
            11/01 GRAN CENTRO UN 02/04 134,83\n\
            Próxima fatura 134,83\n\
            Demais faturas 269,66\n\
            Total para próximas faturas 404,49\n";
        let txns = parse_pasted_text_with_year(itau, 2026).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(
            txns[0].description,
            "GRAN CENTRO UN 01/04 EDUCACAO CURITIBA"
        );
        assert_eq!(txns[0].amount, -13_484);
        assert_eq!(txns[1].amount, -13_483);
    }

    #[test]
    fn parses_pt_br_csv() {
        let content =
            "Data;Descrição;Valor\n15/03/2026;Supermercado;-42,50\n16/03/2026;Salário;2.000,00\n";
        let txns = parse_csv(content).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].amount, -4_250);
        assert_eq!(txns[1].amount, 200_000);
        assert_eq!(txns[1].description, "SALÁRIO");
    }

    #[test]
    fn dispatch_detects_formats() {
        assert_eq!(parse_statement(QIF_SAMPLE, "extrato.qif").unwrap().len(), 2);
        assert_eq!(parse_statement(OFX_SAMPLE, "extrato.ofx").unwrap().len(), 2);
        assert!(parse_statement("isso nao e um extrato", "x.txt").is_err());
    }
}
