//! Contas financeiras (banco, cartão, carteira, empréstimo etc.).

use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountType {
    Bank,
    Credit,
    Cash,
    Asset,
    Investment,
    Savings,
    Wallet,
    Loan,
}

impl AccountType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bank => "bank",
            Self::Credit => "credit",
            Self::Cash => "cash",
            Self::Asset => "asset",
            Self::Investment => "investment",
            Self::Savings => "savings",
            Self::Wallet => "wallet",
            Self::Loan => "loan",
        }
    }

    pub fn parse(text: &str) -> CoreResult<Self> {
        match text {
            "bank" => Ok(Self::Bank),
            "credit" => Ok(Self::Credit),
            "cash" => Ok(Self::Cash),
            "asset" => Ok(Self::Asset),
            "investment" => Ok(Self::Investment),
            "savings" => Ok(Self::Savings),
            "wallet" => Ok(Self::Wallet),
            "loan" => Ok(Self::Loan),
            other => Err(CoreError::InvalidField {
                campo: "tipo de conta",
                valor: other.to_string(),
            }),
        }
    }

    /// Conta-cartão participa do ciclo de fatura.
    pub fn is_credit(&self) -> bool {
        matches!(self, Self::Credit)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    #[serde(rename = "type")]
    pub account_type: AccountType,
    /// Centavos.
    pub initial_balance: i64,
    #[serde(default = "default_true")]
    pub active: bool,
    /// Centavos; 0 = sem limite informado.
    #[serde(default)]
    pub credit_limit: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_day: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_day: Option<u32>,
    /// Taxa mensal do empréstimo em % a.m. como texto decimal exato
    /// (nunca ponto flutuante). Ex.: `"1.99"` = 1,99% a.m.
    #[serde(default)]
    pub loan_monthly_rate: String,
    /// Parcela mínima do empréstimo (centavos).
    #[serde(default)]
    pub loan_min_payment: i64,
}

fn default_true() -> bool {
    true
}

impl Account {
    pub fn validate(&self) -> CoreResult<()> {
        if self.name.trim().is_empty() {
            return Err(CoreError::MissingField("nome da conta"));
        }
        if self.credit_limit < 0 {
            return Err(CoreError::InvalidField {
                campo: "limite de crédito",
                valor: self.credit_limit.to_string(),
            });
        }
        for (label, day) in [
            ("fechamento", self.closing_day),
            ("vencimento", self.due_day),
        ] {
            if let Some(day) = day {
                if !(1..=31).contains(&day) {
                    return Err(CoreError::InvalidField {
                        campo: label,
                        valor: day.to_string(),
                    });
                }
            }
        }
        if self.loan_min_payment < 0 {
            return Err(CoreError::InvalidField {
                campo: "parcela mínima",
                valor: self.loan_min_payment.to_string(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Account {
        Account {
            id: None,
            name: "BANCO".to_string(),
            account_type: AccountType::Bank,
            initial_balance: 0,
            active: true,
            credit_limit: 0,
            closing_day: None,
            due_day: None,
            loan_monthly_rate: "0".to_string(),
            loan_min_payment: 0,
        }
    }

    #[test]
    fn validates_account() {
        assert!(account().validate().is_ok());
        let mut bad = account();
        bad.name = "  ".to_string();
        assert!(bad.validate().is_err());
        let mut bad = account();
        bad.closing_day = Some(32);
        assert!(bad.validate().is_err());
        let mut bad = account();
        bad.credit_limit = -1;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn account_type_round_trip() {
        for text in [
            "bank",
            "credit",
            "cash",
            "asset",
            "investment",
            "savings",
            "wallet",
            "loan",
        ] {
            assert_eq!(AccountType::parse(text).unwrap().as_str(), text);
        }
        assert!(AccountType::parse("unknown").is_err());
        assert!(AccountType::Credit.is_credit());
    }
}
