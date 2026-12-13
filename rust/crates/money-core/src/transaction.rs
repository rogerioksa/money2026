//! Transações e splits — mesmas invariantes do domínio Python.
//!
//! Sinal: `amount` é assinado da perspectiva de `account_id` (saída negativa).
//! Transferência: uma linha com `transfer_account_id`; a conta destino
//! recebe `-amount`. Transação sem categoria é válida (pendente de
//! categorização, ex.: importada).

use crate::date::IsoDate;
use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Split {
    pub category_id: i64,
    /// Centavos assinados; a soma dos splits deve igualar `amount`.
    pub amount: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_center_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub date: IsoDate,
    pub account_id: i64,
    /// Centavos assinados (nunca zero).
    pub amount: i64,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer_account_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_center_id: Option<i64>,
    #[serde(default)]
    pub splits: Vec<Split>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub reconciled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconcile_session_id: Option<i64>,
    #[serde(default)]
    pub doc_issued: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_id: Option<i64>,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub updated_at: String,
}

impl Transaction {
    pub fn validate(&self) -> CoreResult<()> {
        if !self.date.is_valid() {
            return Err(CoreError::InvalidDate(self.date.to_string()));
        }
        if self.amount == 0 {
            return Err(CoreError::ZeroAmount);
        }
        if let Some(dest) = self.transfer_account_id {
            if dest == self.account_id {
                return Err(CoreError::TransferToSameAccount);
            }
            if self.category_id.is_some() || !self.splits.is_empty() {
                return Err(CoreError::TransferWithCategory);
            }
            return Ok(());
        }
        if self.category_id.is_some() && !self.splits.is_empty() {
            return Err(CoreError::CategoryAndSplits);
        }
        if !self.splits.is_empty() {
            let distinct: HashSet<i64> = self.splits.iter().map(|s| s.category_id).collect();
            if distinct.len() != self.splits.len() {
                return Err(CoreError::DuplicateSplitCategory);
            }
            let sum: i64 = self.splits.iter().map(|s| s.amount).sum();
            if sum != self.amount {
                return Err(CoreError::SplitsDoNotSum);
            }
        }
        Ok(())
    }

    /// Valor absoluto (centavos) para relatórios de gasto/receita.
    pub fn abs_amount(&self) -> i64 {
        self.amount.abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Transaction {
        Transaction {
            id: None,
            date: IsoDate::parse("2026-12-01").unwrap(),
            account_id: 1,
            amount: -10_000,
            description: "MERCADO".to_string(),
            category_id: Some(5),
            transfer_account_id: None,
            cost_center_id: None,
            splits: vec![],
            notes: String::new(),
            reconciled: false,
            reconcile_session_id: None,
            doc_issued: false,
            title_id: None,
            external_id: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn valid_single_category() {
        assert!(base().validate().is_ok());
    }

    #[test]
    fn uncategorized_is_valid() {
        let mut txn = base();
        txn.category_id = None;
        assert!(txn.validate().is_ok());
    }

    #[test]
    fn rejects_zero_and_bad_transfer() {
        let mut txn = base();
        txn.amount = 0;
        assert_eq!(txn.validate(), Err(CoreError::ZeroAmount));

        let mut txn = base();
        txn.transfer_account_id = Some(1);
        assert_eq!(txn.validate(), Err(CoreError::TransferToSameAccount));

        let mut txn = base();
        txn.transfer_account_id = Some(2);
        txn.category_id = None;
        txn.splits = vec![Split {
            category_id: 5,
            amount: -10_000,
            cost_center_id: None,
        }];
        assert_eq!(txn.validate(), Err(CoreError::TransferWithCategory));
    }

    #[test]
    fn splits_must_sum_and_be_distinct() {
        let mut txn = base();
        txn.category_id = None;
        txn.splits = vec![
            Split {
                category_id: 5,
                amount: -6_000,
                cost_center_id: None,
            },
            Split {
                category_id: 7,
                amount: -4_000,
                cost_center_id: Some(2),
            },
        ];
        assert!(txn.validate().is_ok());

        txn.splits[1].category_id = 5;
        assert_eq!(txn.validate(), Err(CoreError::DuplicateSplitCategory));

        txn.splits[1].category_id = 7;
        txn.splits[1].amount = -3_999;
        assert_eq!(txn.validate(), Err(CoreError::SplitsDoNotSum));
    }

    #[test]
    fn rejects_category_plus_splits() {
        let mut txn = base();
        txn.splits = vec![Split {
            category_id: 9,
            amount: -10_000,
            cost_center_id: None,
        }];
        assert_eq!(txn.validate(), Err(CoreError::CategoryAndSplits));
    }
}
