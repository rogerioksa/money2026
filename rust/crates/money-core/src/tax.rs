//! Tabelas fiscais BR parametrizadas — paridade com `services/tax_tables.py`.
//!
//! Para anos sem tabela própria usa-se a mais recente conhecida com
//! `estimated = true` — nunca inventar alíquota silenciosamente.

use serde::Serialize;
use std::collections::BTreeMap;

/// Salário mínimo anual por ano (centavos) — base do INSS do MEI (5%).
pub const MINIMUM_WAGE_CENTS: &[(i32, i64)] = &[(2024, 141_200), (2025, 151_800)];

/// Componentes fixos do DAS-MEI (centavos).
pub const DAS_ICMS_CENTS: i64 = 100;
pub const DAS_ISS_CENTS: i64 = 500;

fn round_half_up_div(numerator: i128, denominator: i128) -> i64 {
    if numerator >= 0 {
        ((numerator + denominator / 2) / denominator) as i64
    } else {
        -(((-numerator + denominator / 2) / denominator) as i64)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DasMei {
    pub year: i32,
    pub table_year: i32,
    pub estimated: bool,
    pub minimum_wage_cents: i64,
    pub components_cents: BTreeMap<String, i64>,
    pub monthly_total_cents: i64,
    pub annual_estimate_cents: i64,
    pub activities: Vec<String>,
}

/// DAS-MEI mensal estimado por atividade (`comercio`/`industria`/`servicos`).
pub fn das_mei(year: i32, activities: &[&str]) -> DasMei {
    let (table_year, wage) = MINIMUM_WAGE_CENTS
        .iter()
        .rev()
        .find(|(y, _)| *y <= year)
        .copied()
        .unwrap_or(MINIMUM_WAGE_CENTS[0]);
    let inss = round_half_up_div(i128::from(wage) * 5, 100);
    let acts: Vec<String> = activities.iter().map(|a| a.trim().to_lowercase()).collect();
    let mut components = BTreeMap::new();
    components.insert("inss".to_string(), inss);
    let mut total = inss;
    if acts.iter().any(|a| a == "comercio" || a == "industria") {
        components.insert("icms".to_string(), DAS_ICMS_CENTS);
        total += DAS_ICMS_CENTS;
    }
    if acts.iter().any(|a| a == "servicos") {
        components.insert("iss".to_string(), DAS_ISS_CENTS);
        total += DAS_ISS_CENTS;
    }
    DasMei {
        year,
        table_year,
        estimated: table_year != year,
        minimum_wage_cents: wage,
        components_cents: components,
        monthly_total_cents: total,
        annual_estimate_cents: total * 12,
        activities: acts,
    }
}

/// Tabela progressiva mensal IRPF/Carnê-Leão 2024:
/// (limite superior da base em centavos, alíquota em pontos-base %, parcela a deduzir).
pub const CARNA_LEAO_2024: &[(i64, i64, i64)] = &[
    (211_200, 0, 0),
    (282_665, 750, 15_840),
    (375_105, 1_500, 37_040),
    (466_468, 2_250, 65_173),
    (i64::MAX, 2_750, 88_496),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CarnaLeaoTax {
    pub year: i32,
    pub table_year: i32,
    pub estimated: bool,
    pub taxable_cents: i64,
    /// Alíquota efetiva da faixa em % com 1 casa (ex.: `"27.5"`).
    pub rate_pct: String,
    pub deduction_cents: i64,
    pub tax_cents: i64,
}

fn format_rate_bp(bp: i64) -> String {
    if bp % 100 == 0 {
        (bp / 100).to_string()
    } else {
        format!("{}.{}", bp / 100, (bp % 100) / 10)
    }
}

/// Imposto mensal estimado sobre a base tributável (após deduções).
pub fn carna_leao_tax(taxable_cents: i64, year: i32) -> CarnaLeaoTax {
    let base = taxable_cents.max(0);
    // Somente a tabela de 2024 está versionada por enquanto.
    let table_year = 2024;
    for (limit, rate_bp, deduction) in CARNA_LEAO_2024 {
        if base <= *limit {
            let tax =
                round_half_up_div(i128::from(base) * i128::from(*rate_bp), 10_000) - deduction;
            return CarnaLeaoTax {
                year,
                table_year,
                estimated: table_year != year,
                taxable_cents: base,
                rate_pct: format_rate_bp(*rate_bp),
                deduction_cents: *deduction,
                tax_cents: tax.max(0),
            };
        }
    }
    unreachable!("a faixa final da tabela é aberta")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn das_mei_2025_components_match_python() {
        let servicos = das_mei(2025, &["servicos"]);
        assert_eq!(servicos.monthly_total_cents, 8_090);
        assert_eq!(servicos.components_cents.get("inss"), Some(&7_590));
        assert_eq!(servicos.components_cents.get("iss"), Some(&500));
        assert!(!servicos.estimated);

        let ambos = das_mei(2025, &["comercio", "servicos"]);
        assert_eq!(ambos.monthly_total_cents, 8_190);

        let futuro = das_mei(2099, &["comercio"]);
        assert!(futuro.estimated);
        assert_eq!(futuro.table_year, 2025);
        assert_eq!(futuro.monthly_total_cents, 7_690);
    }

    #[test]
    fn carna_leao_known_values_match_python() {
        assert_eq!(carna_leao_tax(200_000, 2024).tax_cents, 0);
        assert_eq!(carna_leao_tax(500_000, 2024).tax_cents, 49_004);
        assert_eq!(carna_leao_tax(300_000, 2024).tax_cents, 7_960);
        let future = carna_leao_tax(500_000, 2099);
        assert!(future.estimated);
        assert_eq!(future.table_year, 2024);
        assert_eq!(future.rate_pct, "27.5");
    }
}
