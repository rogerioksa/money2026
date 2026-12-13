//! Dinheiro em centavos inteiros. Nunca ponto flutuante para valores.
//!
//! Paridade com `money99.domain.money` (Python): mesmo parsing pt-BR com
//! truncamento para centavos e mesma formatação com separador de milhar `.`.

use crate::error::{CoreError, CoreResult};

/// Converte texto pt-BR (`1.234,56`, `-R$ 10,00`) em centavos.
pub fn parse_brl(text: &str) -> CoreResult<i64> {
    let cleaned: String = text.trim().replace("R$", "").replace([' ', '\u{00a0}'], "");
    if cleaned.is_empty() {
        return Err(CoreError::InvalidMoney(text.to_string()));
    }
    let (negative, digits) = match cleaned.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start_matches(['-', '+'])),
        None => (false, cleaned.trim_start_matches(['-', '+'])),
    };
    if digits.is_empty()
        || !digits
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return Err(CoreError::InvalidMoney(text.to_string()));
    }
    // Com vírgula: pontos são milhar e a vírgula é o decimal. Sem vírgula,
    // o ponto é decimal (como no Decimal do Python).
    let normalized: String = if digits.contains(',') {
        digits.replace('.', "").replace(',', ".")
    } else {
        digits.to_string()
    };
    let cents = decimal_str_to_cents(&normalized)
        .ok_or_else(|| CoreError::InvalidMoney(text.to_string()))?;
    Ok(if negative { -cents } else { cents })
}

fn decimal_str_to_cents(normalized: &str) -> Option<i64> {
    let (int_part, frac_part) = match normalized.split_once('.') {
        Some((i, f)) => (i, f),
        None => (normalized, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    if normalized.matches('.').count() > 1 {
        return None;
    }
    let int_value: i64 = if int_part.is_empty() {
        0
    } else {
        int_part.parse().ok()?
    };
    let mut frac_cents: i64 = 0;
    let mut digits = frac_part.chars();
    if let Some(d1) = digits.next() {
        frac_cents += d1.to_digit(10)? as i64 * 10;
    }
    if let Some(d2) = digits.next() {
        frac_cents += d2.to_digit(10)? as i64;
    }
    // Frações além de 2 casas são truncadas (paridade com int(Decimal*100)).
    int_value.checked_mul(100)?.checked_add(frac_cents)
}

/// Formata centavos como texto pt-BR (`1.234,56`), sem o símbolo por padrão.
pub fn format_brl(cents: i64) -> String {
    format_brl_inner(cents, false)
}

/// Como [`format_brl`], com o prefixo `R$ ` (respeitando o sinal).
pub fn format_brl_with_symbol(cents: i64) -> String {
    format_brl_inner(cents, true)
}

fn format_brl_inner(cents: i64, with_symbol: bool) -> String {
    let negative = cents < 0;
    let absolute = cents.unsigned_abs();
    let integer = group_thousands(absolute / 100);
    let body = format!("{integer},{:02}", absolute % 100);
    let sign = if negative { "-" } else { "" };
    if with_symbol {
        format!("{sign}R$ {body}")
    } else {
        format!("{sign}{body}")
    }
}

fn group_thousands(value: u64) -> String {
    let digits = value.to_string();
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, byte) in bytes.iter().enumerate() {
        if idx > 0 && (bytes.len() - idx) % 3 == 0 {
            out.push('.');
        }
        out.push(*byte as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pt_br_values() {
        assert_eq!(parse_brl("1.234,56").unwrap(), 123_456);
        assert_eq!(parse_brl("1234,56").unwrap(), 123_456);
        assert_eq!(parse_brl("-R$ 10,00").unwrap(), -1_000);
        assert_eq!(parse_brl("0,05").unwrap(), 5);
        assert_eq!(parse_brl("100").unwrap(), 10_000);
        assert_eq!(parse_brl("1.5").unwrap(), 150);
        assert_eq!(parse_brl("1,005").unwrap(), 100);
    }

    #[test]
    fn rejects_invalid_money() {
        assert!(parse_brl("").is_err());
        assert!(parse_brl("abc").is_err());
        assert!(parse_brl("-").is_err());
        // Paridade com o Python: pontos antes da vírgula são milhar e somem.
        assert_eq!(parse_brl("1.2.3,4").unwrap(), 12_340);
    }

    #[test]
    fn formats_pt_br_values() {
        assert_eq!(format_brl(123_456), "1.234,56");
        assert_eq!(format_brl(-1_000), "-10,00");
        assert_eq!(format_brl(5), "0,05");
        assert_eq!(format_brl(0), "0,00");
        assert_eq!(format_brl_with_symbol(123_456), "R$ 1.234,56");
        assert_eq!(format_brl_with_symbol(-250), "-R$ 2,50");
    }

    #[test]
    fn round_trips() {
        for cents in [0, 1, 99, 100, 123_456, -9_876_543] {
            assert_eq!(parse_brl(&format_brl(cents)).unwrap(), cents);
        }
    }

    #[test]
    fn randomized_round_trip_preserves_cents() {
        let mut state: u64 = 0x5EED_1234;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 11) as i64
        };
        for _ in 0..2000 {
            let cents = next() % 200_000_000 - 100_000_000;
            assert_eq!(
                parse_brl(&format_brl(cents)).unwrap(),
                cents,
                "cents={cents}"
            );
            assert_eq!(
                parse_brl(&format_brl_with_symbol(cents)).unwrap(),
                cents,
                "cents={cents}"
            );
        }
    }
}
