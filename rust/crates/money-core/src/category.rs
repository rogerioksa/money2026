//! Categorias receita/despesa com hierarquia (roll-up para ancestrais).

use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CategoryKind {
    Income,
    Expense,
}

impl CategoryKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Income => "income",
            Self::Expense => "expense",
        }
    }

    pub fn parse(text: &str) -> CoreResult<Self> {
        match text {
            "income" => Ok(Self::Income),
            "expense" => Ok(Self::Expense),
            other => Err(CoreError::InvalidField {
                campo: "tipo de categoria",
                valor: other.to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    pub kind: CategoryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<i64>,
}

impl Category {
    pub fn validate(&self) -> CoreResult<()> {
        if self.name.trim().is_empty() {
            return Err(CoreError::MissingField("nome da categoria"));
        }
        if self.parent_id == self.id && self.id.is_some() {
            return Err(CoreError::InvalidField {
                campo: "categoria pai",
                valor: self.name.clone(),
            });
        }
        Ok(())
    }
}

/// Soma os totais das subcategorias nos ancestrais (roll-up de orçamento/
/// gastos). `parents` mapeia categoria → pai. Ciclos são interrompidos.
pub fn rollup_totals(
    totals: &BTreeMap<i64, i64>,
    parents: &HashMap<i64, Option<i64>>,
) -> BTreeMap<i64, i64> {
    let mut rolled: BTreeMap<i64, i64> = BTreeMap::new();
    for (category_id, value) in totals {
        let mut current = Some(*category_id);
        let mut guard = 0usize;
        while let Some(id) = current {
            guard += 1;
            if guard > 10_000 {
                break;
            }
            *rolled.entry(id).or_insert(0) += *value;
            current = parents.get(&id).copied().flatten();
        }
    }
    rolled
}

/// Categorias padrão semeadas em perfis novos (paridade com o seed atual).
pub const DEFAULT_CATEGORIES: &[(&str, CategoryKind)] = &[
    ("Salário", CategoryKind::Income),
    ("Outras receitas", CategoryKind::Income),
    ("Moradia", CategoryKind::Expense),
    ("Alimentação", CategoryKind::Expense),
    ("Transporte", CategoryKind::Expense),
    ("Saúde", CategoryKind::Expense),
    ("Educação", CategoryKind::Expense),
    ("Lazer", CategoryKind::Expense),
    ("Compras", CategoryKind::Expense),
    ("Impostos e taxas", CategoryKind::Expense),
    ("Investimentos", CategoryKind::Expense),
    ("Outras despesas", CategoryKind::Expense),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_up_to_ancestors() {
        let mut parents: HashMap<i64, Option<i64>> = HashMap::new();
        parents.insert(1, None);
        parents.insert(2, Some(1));
        parents.insert(3, Some(2));
        parents.insert(4, Some(1));
        let totals: BTreeMap<i64, i64> = [(3, 100), (4, 50), (1, 10)].into_iter().collect();
        let rolled = rollup_totals(&totals, &parents);
        assert_eq!(rolled.get(&3), Some(&100));
        assert_eq!(rolled.get(&2), Some(&100));
        assert_eq!(rolled.get(&1), Some(&160));
        assert_eq!(rolled.get(&4), Some(&50));
    }
}
