//! Fatura de cartão de crédito (BR): ciclo de fechamento, vencimento em
//! dia útil e divisão em parcelas. Portado de `services/cards.py`.

use crate::calendar::next_business_day;
use crate::date::{days_in_month, IsoDate};
use crate::error::{CoreError, CoreResult};

fn clamp_day(year: i32, month: u32, day: u32) -> IsoDate {
    IsoDate {
        year,
        month,
        day: day.min(days_in_month(year, month)),
    }
}

/// `(início, fechamento)` do ciclo que contém a compra. O fechamento é o
/// dia `closing_day` do mês da compra; compras após esse dia (já com o
/// dia limitado ao mês) entram no ciclo seguinte.
pub fn cycle_for(purchase: IsoDate, closing_day: u32) -> (IsoDate, IsoDate) {
    let mut end = clamp_day(purchase.year, purchase.month, closing_day);
    if purchase > end {
        end = end.add_months_from_anchor(1, closing_day);
    }
    let start = end.add_months_from_anchor(-1, closing_day).add_days(1);
    (start, end)
}

/// Vencimento do ciclo: `due_day` do mês do fechamento (ou +10 dias quando
/// não informado); se cair até o fechamento, vai para o mês seguinte.
/// Ajustado para o próximo dia útil bancário.
pub fn due_for_cycle(cycle_end: IsoDate, due_day: Option<u32>) -> IsoDate {
    let candidate = match due_day {
        None => cycle_end.add_days(10),
        Some(day) => {
            let in_month = clamp_day(cycle_end.year, cycle_end.month, day);
            if in_month <= cycle_end {
                cycle_end.add_months_from_anchor(1, day)
            } else {
                in_month
            }
        }
    };
    next_business_day(candidate)
}

/// Ciclo da parcela `index` (0-based) de uma compra parcelada.
pub fn cycle_for_parcel(purchase: IsoDate, closing_day: u32, index: i64) -> (IsoDate, IsoDate) {
    let (base_start, base_end) = cycle_for(purchase, closing_day);
    let end = base_end.add_months_from_anchor(index, closing_day);
    let start = if index == 0 {
        base_start
    } else {
        base_end
            .add_months_from_anchor(index - 1, closing_day)
            .add_days(1)
    };
    (start, end)
}

/// Divide o total em parcelas: base igual, resto distribuído nas primeiras.
pub fn installment_amounts(total_cents: i64, installments: i64) -> CoreResult<Vec<i64>> {
    if total_cents <= 0 {
        return Err(CoreError::InvalidField {
            campo: "valor da compra",
            valor: total_cents.to_string(),
        });
    }
    if !(1..=60).contains(&installments) {
        return Err(CoreError::InvalidField {
            campo: "parcelas",
            valor: installments.to_string(),
        });
    }
    let n = installments;
    let base = total_cents / n;
    let remainder = total_cents % n;
    Ok((0..n)
        .map(|i| base + if i < remainder { 1 } else { 0 })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> IsoDate {
        IsoDate::parse(text).unwrap()
    }

    #[test]
    fn cycles_follow_closing_day() {
        assert_eq!(
            cycle_for(d("2026-12-10"), 25),
            (d("2026-11-26"), d("2026-12-25"))
        );
        assert_eq!(
            cycle_for(d("2026-12-26"), 25),
            (d("2026-12-26"), d("2027-01-25"))
        );
        // Dia do fechamento entra no ciclo que fecha naquele dia.
        assert_eq!(
            cycle_for(d("2026-12-25"), 25),
            (d("2026-11-26"), d("2026-12-25"))
        );
        // Fechamento 31 em fevereiro: limitado a 28/02.
        assert_eq!(
            cycle_for(d("2026-02-10"), 31),
            (d("2026-02-01"), d("2026-02-28"))
        );
    }

    #[test]
    fn parcel_cycles_advance_monthly() {
        assert_eq!(
            cycle_for_parcel(d("2026-12-10"), 25, 1),
            (d("2026-12-26"), d("2027-01-25"))
        );
        assert_eq!(
            cycle_for_parcel(d("2026-12-10"), 25, 2),
            (d("2027-01-26"), d("2027-02-25"))
        );
    }

    #[test]
    fn due_date_rolls_to_business_day() {
        // Vencimento dia 10/01/2027 (domingo) -> segunda 11/01/2027.
        assert_eq!(
            due_for_cycle(d("2026-12-25"), Some(10)).to_string(),
            "2027-01-11"
        );
        // Sem due_day: +10 dias corridos, ajustado ao dia útil.
        assert_eq!(
            due_for_cycle(d("2026-12-25"), None).to_string(),
            "2027-01-04"
        );
        // due_day anterior ao fechamento cai no mês seguinte.
        assert_eq!(
            due_for_cycle(d("2026-12-25"), Some(5)).to_string(),
            "2027-01-05"
        );
    }

    #[test]
    fn installments_split_with_remainder_first() {
        assert_eq!(
            installment_amounts(10_000, 3).unwrap(),
            vec![3334, 3333, 3333]
        );
        assert_eq!(installment_amounts(10_000, 1).unwrap(), vec![10_000]);
        assert!(installment_amounts(0, 1).is_err());
        assert!(installment_amounts(100, 0).is_err());
        assert!(installment_amounts(100, 61).is_err());
    }

    #[test]
    fn randomized_cycles_and_installments_hold_invariants() {
        let mut state: u64 = 0xC0FF_EE12;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            state >> 11
        };
        for _ in 0..500 {
            let year = 2024 + (next() % 4) as i32;
            let month = 1 + (next() % 12) as u32;
            let day = 1 + (next() % u64::from(days_in_month(year, month))) as u32;
            let purchase = IsoDate { year, month, day };
            let closing = 1 + (next() % 31) as u32;
            let (start, end) = cycle_for(purchase, closing);
            assert!(
                start <= purchase && purchase <= end,
                "{purchase} fora de {start}..={end}"
            );
            let mut prev_end: Option<IsoDate> = None;
            for index in 0..4 {
                let (s, e) = cycle_for_parcel(purchase, closing, index);
                if let Some(prev) = prev_end {
                    assert_eq!(s, prev.add_days(1), "ciclos nao encadeados");
                }
                prev_end = Some(e);
                let due = due_for_cycle(e, Some(1 + (next() % 28) as u32));
                assert!(due > e, "vencimento {due} <= fechamento {e}");
                let due_none = due_for_cycle(e, None);
                assert!(due_none > e);
            }
            let total = 1 + (next() % 1_000_000) as i64;
            let n = 1 + (next() % 60) as i64;
            let parts = installment_amounts(total, n).unwrap();
            assert_eq!(parts.iter().sum::<i64>(), total);
            let max = *parts.iter().max().unwrap();
            let min = *parts.iter().min().unwrap();
            assert!(max - min <= 1, "parcelas desbalanceadas: {parts:?}");
        }
    }
}
