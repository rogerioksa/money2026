//! Calendário de dias úteis bancários (Brasil) — feriados nacionais fixos
//! e computáveis (Páscoa gregoriana, Carnaval, Corpus Christi).

use crate::date::{days_from_civil, IsoDate};

/// Domingo de Páscoa pelo algoritmo gregoriano (Anonymous).
pub fn easter_sunday(year: i32) -> IsoDate {
    let a = year.rem_euclid(19);
    let b = year.div_euclid(100);
    let c = year.rem_euclid(100);
    let (d, e) = (b.div_euclid(4), b.rem_euclid(4));
    let f = (b + 8).div_euclid(25);
    let g = (b - f + 1).div_euclid(3);
    let h = (19 * a + b - d - g + 15).rem_euclid(30);
    let i = c.div_euclid(4);
    let k = c.rem_euclid(4);
    let weekday = (32 + 2 * e + 2 * i - h - k).rem_euclid(7);
    let correction = (a + 11 * h + 22 * weekday).div_euclid(451);
    let month = (h + weekday - 7 * correction + 114).div_euclid(31) as u32;
    let day = (((h + weekday - 7 * correction + 114).rem_euclid(31)) + 1) as u32;
    IsoDate { year, month, day }
}

const FIXED_HOLIDAYS: &[(u32, u32)] = &[
    (1, 1),
    (4, 21),
    (5, 1),
    (9, 7),
    (10, 12),
    (11, 2),
    (11, 15),
    (11, 20),
    (12, 25),
];

pub fn national_holidays(year: i32) -> Vec<IsoDate> {
    let easter = easter_sunday(year);
    let mut holidays: Vec<IsoDate> = FIXED_HOLIDAYS
        .iter()
        .map(|&(month, day)| IsoDate { year, month, day })
        .collect();
    holidays.push(easter.add_days(-48)); // segunda-feira de Carnaval
    holidays.push(easter.add_days(-47)); // terça-feira de Carnaval
    holidays.push(easter.add_days(-2)); // Sexta-feira Santa
    holidays.push(easter.add_days(60)); // Corpus Christi
    holidays
}

/// Dia da semana: 0 = segunda … 6 = domingo (1970-01-01 foi quinta).
pub fn weekday(date: IsoDate) -> i64 {
    let days = days_from_civil(date.year, date.month, date.day);
    (days + 3).rem_euclid(7)
}

pub fn is_business_day(date: IsoDate) -> bool {
    weekday(date) < 5 && !national_holidays(date.year).contains(&date)
}

/// Primeiro dia útil bancário a partir de `date` (inclusive).
pub fn next_business_day(date: IsoDate) -> IsoDate {
    let mut current = date;
    while !is_business_day(current) {
        current = current.add_days(1);
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(year: i32, month: u32, day: u32) -> IsoDate {
        IsoDate { year, month, day }
    }

    #[test]
    fn easter_and_holidays_match_known_dates() {
        assert_eq!(easter_sunday(2026).to_string(), "2026-04-05");
        assert_eq!(easter_sunday(2025).to_string(), "2025-04-20");
        let holidays = national_holidays(2026);
        assert!(holidays.contains(&d(2026, 12, 25))); // Natal
        assert!(holidays.contains(&d(2026, 2, 16))); // Carnaval (seg)
        assert!(holidays.contains(&d(2026, 2, 17))); // Carnaval (ter)
        assert!(holidays.contains(&d(2026, 4, 3))); // Sexta-feira Santa
        assert!(holidays.contains(&d(2026, 6, 4))); // Corpus Christi
    }

    #[test]
    fn business_days_skip_weekends_and_holidays() {
        // 2026-12-25 é sexta-feira de Natal -> próximo útil: segunda 28/12.
        assert_eq!(next_business_day(d(2026, 12, 25)).to_string(), "2026-12-28");
        // 2026-12-24 (quinta) é útil.
        assert!(is_business_day(d(2026, 12, 24)));
        // 2026-12-26/27 (sáb/dom) não são úteis.
        assert!(!is_business_day(d(2026, 12, 26)));
        assert!(!is_business_day(d(2026, 12, 27)));
        assert_eq!(weekday(d(1970, 1, 1)), 3); // quinta
    }

    #[test]
    fn randomized_next_business_day_is_business_day() {
        let mut state: u64 = 0xCA1E_9876;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            state >> 11
        };
        for _ in 0..500 {
            let year = 2024 + (next() % 4) as i32;
            let month = 1 + (next() % 12) as u32;
            let day = 1 + (next() % 28) as u32;
            let date = d(year, month, day);
            let result = next_business_day(date);
            assert!(result >= date, "{date} -> {result}");
            assert!(is_business_day(result), "{date} -> {result} nao e util");
        }
    }
}
