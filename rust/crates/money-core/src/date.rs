//! Datas ISO `AAAA-MM-DD` (formato único da API) com calendário real.

use crate::error::{CoreError, CoreResult};

/// Serializa como string ISO `AAAA-MM-DD` (formato único da API/banco).
impl serde::Serialize for IsoDate {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for IsoDate {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        IsoDate::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IsoDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl IsoDate {
    pub fn new(year: i32, month: u32, day: u32) -> CoreResult<Self> {
        let date = Self { year, month, day };
        if !date.is_valid() {
            return Err(CoreError::InvalidDate(date.to_string()));
        }
        Ok(date)
    }

    pub fn parse(text: &str) -> CoreResult<Self> {
        let parts: Vec<&str> = text.split('-').collect();
        if parts.len() != 3 {
            return Err(CoreError::InvalidDate(text.to_string()));
        }
        let year: i32 = parts[0]
            .parse()
            .map_err(|_| CoreError::InvalidDate(text.to_string()))?;
        let month: u32 = parts[1]
            .parse()
            .map_err(|_| CoreError::InvalidDate(text.to_string()))?;
        let day: u32 = parts[2]
            .parse()
            .map_err(|_| CoreError::InvalidDate(text.to_string()))?;
        Self::new(year, month, day)
    }

    pub fn is_valid(&self) -> bool {
        (1900..=2200).contains(&self.year)
            && (1..=12).contains(&self.month)
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
    }

    /// Chave mensal `AAAA-MM` (comparação lexicográfica, como no app atual).
    pub fn month_key(&self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    /// Mesma data com `delta` meses, limitada ao último dia do mês-alvo
    /// (âncora de recorrências: 31/01 + 1 mês = 28/02).
    pub fn add_months_clamped(&self, delta: i64) -> Self {
        let total = i64::from(self.year) * 12 + i64::from(self.month) - 1 + delta;
        let year = total.div_euclid(12) as i32;
        let month = (total.rem_euclid(12) + 1) as u32;
        let day = self.day.min(days_in_month(year, month));
        Self { year, month, day }
    }

    pub fn add_days(&self, delta: i64) -> Self {
        let serial = days_from_civil(self.year, self.month, self.day) + delta;
        civil_from_days(serial)
    }

    /// Soma um mês preservando o dia âncora informado (pode ser 29–31).
    pub fn add_months_from_anchor(&self, delta: i64, anchor_day: u32) -> Self {
        let mut shifted = self.add_months_clamped(delta);
        shifted.day = anchor_day.min(days_in_month(shifted.year, shifted.month));
        shifted
    }
}

impl std::str::FromStr for IsoDate {
    type Err = CoreError;

    fn from_str(text: &str) -> CoreResult<Self> {
        IsoDate::parse(text)
    }
}

impl std::fmt::Display for IsoDate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Dias desde 1970-01-01 (algoritmo civil de Howard Hinnant).
pub(crate) fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(if month <= 2 { year - 1 } else { year });
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(serial: i64) -> IsoDate {
    let z = serial + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    IsoDate {
        year: (if month <= 2 { year + 1 } else { year }) as i32,
        month,
        day,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates_real_dates() {
        assert_eq!(
            IsoDate::parse("2026-02-28").unwrap(),
            IsoDate {
                year: 2026,
                month: 2,
                day: 28
            }
        );
        assert!(IsoDate::parse("2026-02-29").is_err());
        assert!(IsoDate::parse("2024-02-29").is_ok());
        assert!(IsoDate::parse("2026-13-01").is_err());
        assert!(IsoDate::parse("28/02/2026").is_err());
    }

    #[test]
    fn adds_months_with_clamp() {
        let jan31 = IsoDate::parse("2026-01-31").unwrap();
        assert_eq!(jan31.add_months_clamped(1).to_string(), "2026-02-28");
        assert_eq!(
            IsoDate::parse("2026-01-31")
                .unwrap()
                .add_months_from_anchor(2, 31)
                .to_string(),
            "2026-03-31"
        );
        assert_eq!(
            IsoDate::parse("2026-12-15")
                .unwrap()
                .add_months_clamped(1)
                .to_string(),
            "2027-01-15"
        );
    }

    #[test]
    fn adds_days_across_months() {
        assert_eq!(
            IsoDate::parse("2026-01-31")
                .unwrap()
                .add_days(1)
                .to_string(),
            "2026-02-01"
        );
        assert_eq!(
            IsoDate::parse("2024-02-28")
                .unwrap()
                .add_days(1)
                .to_string(),
            "2024-02-29"
        );
        assert_eq!(
            IsoDate::parse("2026-03-01")
                .unwrap()
                .add_days(-1)
                .to_string(),
            "2026-02-28"
        );
    }
}
