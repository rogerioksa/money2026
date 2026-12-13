//! Payload Pix BR Code (copia e cola) — paridade com `domain/pix.py`.

use crate::error::{CoreError, CoreResult};

fn field(id: &str, value: &str) -> String {
    format!("{id}{:02}{value}", value.len())
}

/// CRC16-CCITT (0xFFFF) sobre o payload ASCII, como no BR Code.
pub fn crc16_ccitt(payload: &str) -> String {
    let mut crc: u16 = 0xFFFF;
    for byte in payload.bytes() {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    format!("{crc:04X}")
}

/// Remove acentos comuns do português e limita o tamanho (BR Code).
fn normalize_text(value: &str, max_len: usize) -> String {
    let mut out = String::new();
    let mut last_was_space = true; // colapsa espaços e apara o início
    for ch in value.chars() {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'A',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
            'ç' | 'Ç' => 'C',
            'ñ' | 'Ñ' => 'N',
            c if c.is_ascii_alphanumeric() || c == ' ' => c.to_ascii_uppercase(),
            _ => ' ',
        };
        if mapped == ' ' {
            if !last_was_space {
                out.push(' ');
                last_was_space = true;
            }
        } else {
            out.push(mapped);
            last_was_space = false;
        }
    }
    let trimmed = out.trim_end().to_string();
    let limited: String = trimmed.chars().take(max_len).collect();
    if limited.is_empty() {
        "CLIENTE".to_string()
    } else {
        limited
    }
}

pub fn sanitize_txid(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(25)
        .collect();
    if cleaned.is_empty() {
        "FATURA".to_string()
    } else {
        cleaned
    }
}

/// BR Code copia-e-cola para Pix estático (valor presente, em centavos).
pub fn build_pix_payload(
    pix_key: &str,
    amount_cents: i64,
    txid: &str,
    receiver_name: &str,
    receiver_city: &str,
) -> CoreResult<String> {
    let key = pix_key.trim();
    if key.is_empty() {
        return Err(CoreError::PixKeyRequired);
    }
    if amount_cents <= 0 {
        return Err(CoreError::PixAmountNotPositive);
    }
    let amount = format!("{}.{:02}", amount_cents / 100, amount_cents % 100);
    let gui = format!("{}{}", field("00", "BR.GOV.BCB.PIX"), field("01", key));
    let city = if receiver_city.trim().is_empty() {
        "BRASIL"
    } else {
        receiver_city
    };
    let merchant = [
        field("00", "01"),
        field("26", &gui),
        field("52", "0000"),
        field("53", "986"),
        field("54", &amount),
        field("55", "0"),
        field("58", "BR"),
        field("59", &normalize_text(receiver_name, 25)),
        field("60", &normalize_text(city, 15)),
        field("62", &field("05", &sanitize_txid(txid))),
    ]
    .concat();
    let base = format!("{merchant}6304");
    Ok(format!("{base}{}", crc16_ccitt(&base)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_known_vector() {
        // Vetor clássico CRC-16/CCITT-FALSE de "123456789" = 0x29B1.
        assert_eq!(crc16_ccitt("123456789"), "29B1");
    }

    #[test]
    fn builds_standard_payload() {
        let payload =
            build_pix_payload("loja@exemplo.com", 29_000, "FATURA1", "Loja Exemplo", "").unwrap();
        assert!(payload.starts_with("00020126380014BR.GOV.BCB.PIX0116loja@exemplo.com"));
        assert!(payload.contains("5406290.00"));
        assert!(payload.contains("5912LOJA EXEMPLO"));
        // Os últimos 4 caracteres são o CRC do restante.
        let (head, crc) = payload.split_at(payload.len() - 4);
        assert_eq!(crc16_ccitt(head), crc);
    }

    #[test]
    fn normalizes_receiver_and_txid() {
        let payload =
            build_pix_payload("a@b.com", 100, "fatura #1!", "Açúcar Café", "São Paulo").unwrap();
        assert!(payload.contains("ACUCAR CAFE"));
        assert!(payload.contains("SAO PAULO"));
        assert_eq!(sanitize_txid(""), "FATURA");
        assert_eq!(sanitize_txid("a#1!"), "a1");
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(
            build_pix_payload(" ", 100, "T1", "", ""),
            Err(CoreError::PixKeyRequired)
        );
        assert_eq!(
            build_pix_payload("a@b.com", 0, "T1", "", ""),
            Err(CoreError::PixAmountNotPositive)
        );
    }
}
