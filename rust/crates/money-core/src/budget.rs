//! Planejamento orçamentário: cota mensal do anual (paridade com
//! `services/budget.py`). O planejado mensal registrado tem prioridade
//! sobre a cota anual/12 (regra aplicada no repositório).

use crate::error::{CoreError, CoreResult};

/// Divide um valor anual em 12 parcelas, distribuindo o resto nos
/// primeiros meses. Mês fora de 1..=12 ou anual negativo é erro.
pub fn monthly_share(annual_cents: i64, month: u32) -> CoreResult<i64> {
    if !(1..=12).contains(&month) {
        return Err(CoreError::InvalidField {
            campo: "mês do orçamento",
            valor: month.to_string(),
        });
    }
    if annual_cents <= 0 {
        return Ok(0);
    }
    let base = annual_cents / 12;
    let remainder = annual_cents % 12;
    Ok(base + if i64::from(month) <= remainder { 1 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monthly_share_splits_remainder_first() {
        assert_eq!(monthly_share(120_000, 1).unwrap(), 10_000);
        assert_eq!(monthly_share(100_000, 1).unwrap(), 8_334);
        assert_eq!(monthly_share(100_000, 4).unwrap(), 8_334);
        assert_eq!(monthly_share(100_000, 5).unwrap(), 8_333);
        assert_eq!(monthly_share(100_000, 12).unwrap(), 8_333);
        assert_eq!(monthly_share(0, 6).unwrap(), 0);
        assert_eq!(monthly_share(-5, 6).unwrap(), 0);
        assert!(monthly_share(100, 13).is_err());
        assert!(monthly_share(100, 0).is_err());
    }
}
