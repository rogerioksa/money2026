//! Parser de boleto pela linha digitável (47 dígitos) — paridade com
//! `domain/boleto.py`: DVs de campo (módulo 10), DV geral (módulo 11),
//! fator de vencimento em ciclos de 9000 dias desde 1997-10-07.

use crate::date::IsoDate;
use crate::error::{CoreError, CoreResult};
use serde::Serialize;

const FACTOR_BASE: (i32, u32, u32) = (1997, 10, 7);
const FACTOR_NEW_ERA: (i32, u32, u32) = (2026, 2, 22);

fn mod10_digit(field: &str) -> char {
    let mut total: u32 = 0;
    let mut weight = 2u32;
    for ch in field.chars().rev() {
        let digit = ch.to_digit(10).unwrap_or(0);
        let mut product = digit * weight;
        if product > 9 {
            product -= 9;
        }
        total += product;
        weight = if weight == 2 { 1 } else { 2 };
    }
    char::from_digit((10 - (total % 10)) % 10, 10).unwrap_or('0')
}

fn mod11_barcode_digit(without_dv: &str) -> char {
    let mut total: u32 = 0;
    let mut weight = 2u32;
    for ch in without_dv.chars().rev() {
        total += ch.to_digit(10).unwrap_or(0) * weight;
        weight = if weight >= 9 { 2 } else { weight + 1 };
    }
    let digit = 11 - (total % 11);
    if digit >= 10 {
        '1'
    } else {
        char::from_digit(digit, 10).unwrap_or('1')
    }
}

fn due_date_from_factor(factor: i64, reference: IsoDate) -> IsoDate {
    let base = IsoDate {
        year: FACTOR_BASE.0,
        month: FACTOR_BASE.1,
        day: FACTOR_BASE.2,
    };
    let first = base.add_days(factor);
    let mut candidates = vec![first];
    if factor >= 1000 {
        let era = IsoDate {
            year: FACTOR_NEW_ERA.0,
            month: FACTOR_NEW_ERA.1,
            day: FACTOR_NEW_ERA.2,
        };
        candidates.push(era.add_days(factor - 1000));
    }
    candidates
        .into_iter()
        .min_by_key(|d| (serial_of(*d) - serial_of(reference)).abs())
        .unwrap_or(reference)
}

fn serial_of(date: IsoDate) -> i64 {
    crate::date::days_from_civil(date.year, date.month, date.day)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Boleto {
    pub bank_code: String,
    pub currency: String,
    /// Centavos.
    pub amount_cents: i64,
    pub due_date: IsoDate,
    pub barcode: String,
    pub linha_digitavel: String,
}

/// Converte a linha digitável (formatada ou não) nos dados do boleto.
pub fn parse_boleto_line(text: &str, reference: IsoDate) -> CoreResult<Boleto> {
    let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 47 {
        return Err(CoreError::InvalidBoletoLine(
            "linha digitável deve ter 47 dígitos".to_string(),
        ));
    }
    let field1 = &digits[0..10];
    let field2 = &digits[10..21];
    let field3 = &digits[21..32];
    let general_dv = &digits[32..33];
    let field5 = &digits[33..47];
    if mod10_digit(&field1[..9]) != field1.chars().nth(9).unwrap_or(' ') {
        return Err(CoreError::InvalidBoletoLine(
            "dígito verificador do campo 1 inválido".into(),
        ));
    }
    if mod10_digit(&field2[..10]) != field2.chars().last().unwrap_or(' ') {
        return Err(CoreError::InvalidBoletoLine(
            "dígito verificador do campo 2 inválido".into(),
        ));
    }
    if mod10_digit(&field3[..10]) != field3.chars().last().unwrap_or(' ') {
        return Err(CoreError::InvalidBoletoLine(
            "dígito verificador do campo 3 inválido".into(),
        ));
    }
    let bank_code = field1[0..3].to_string();
    let currency = field1[3..4].to_string();
    let free_field = format!("{}{}{}", &field1[4..9], &field2[..10], &field3[..10]);
    let factor_text = &field5[0..4];
    let amount_text = &field5[4..14];
    let factor: i64 = factor_text.parse().unwrap_or(0);
    let amount_cents: i64 = amount_text.parse().unwrap_or(0);
    let barcode_without_dv = format!("{bank_code}{currency}{factor_text}{amount_text}{free_field}");
    if mod11_barcode_digit(&barcode_without_dv) != general_dv.chars().next().unwrap_or(' ') {
        return Err(CoreError::InvalidBoletoLine(
            "dígito verificador geral do boleto inválido".into(),
        ));
    }
    if amount_cents <= 0 {
        return Err(CoreError::InvalidBoletoLine(
            "valor do boleto deve ser positivo".into(),
        ));
    }
    let mut barcode_chars = barcode_without_dv.chars().collect::<Vec<_>>();
    barcode_chars.insert(4, general_dv.chars().next().unwrap_or('0'));
    Ok(Boleto {
        bank_code,
        currency,
        amount_cents,
        due_date: due_date_from_factor(factor, reference),
        barcode: barcode_chars.into_iter().collect(),
        linha_digitavel: digits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_line() {
        let line = "00191234546789012345767890123457813220000012345";
        let parsed = parse_boleto_line(line, IsoDate::parse("2026-12-11").unwrap()).unwrap();
        assert_eq!(parsed.bank_code, "001");
        assert_eq!(parsed.amount_cents, 12345);
        assert_eq!(parsed.barcode.len(), 44);
    }

    #[test]
    fn rejects_bad_check_digit() {
        let mut line = "00191234546789012345767890123457813220000012345".to_string();
        line.replace_range(9..10, if &line[9..10] == "0" { "1" } else { "0" });
        assert!(parse_boleto_line(&line, IsoDate::parse("2026-12-11").unwrap()).is_err());
        assert!(parse_boleto_line("123", IsoDate::parse("2026-12-11").unwrap()).is_err());
    }
}
