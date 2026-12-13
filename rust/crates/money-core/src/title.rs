//! Títulos a pagar/receber (CAR/CAP) e baixa parcial/total.

use crate::date::IsoDate;
use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleType {
    Payable,
    Receivable,
}

impl TitleType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Payable => "payable",
            Self::Receivable => "receivable",
        }
    }

    pub fn parse(text: &str) -> CoreResult<Self> {
        match text {
            "payable" => Ok(Self::Payable),
            "receivable" => Ok(Self::Receivable),
            other => Err(CoreError::InvalidField {
                campo: "tipo de título",
                valor: other.to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TitleStatus {
    #[default]
    Open,
    Partial,
    Paid,
    Cancelled,
}

impl TitleStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Partial => "partial",
            Self::Paid => "paid",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(text: &str) -> CoreResult<Self> {
        match text {
            "open" => Ok(Self::Open),
            "partial" => Ok(Self::Partial),
            "paid" => Ok(Self::Paid),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(CoreError::InvalidField {
                campo: "status do título",
                valor: other.to_string(),
            }),
        }
    }

    pub fn is_open_like(&self) -> bool {
        matches!(self, Self::Open | Self::Partial)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(rename = "type")]
    pub title_type: TitleType,
    pub description: String,
    /// Centavos (sempre positivo).
    pub amount: i64,
    pub due_date: IsoDate,
    #[serde(default)]
    pub status: TitleStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_center_id: Option<i64>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub paid_date: String,
    #[serde(default)]
    pub paid_amount: i64,
    #[serde(default)]
    pub favorecido: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorecido_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invoice_id: Option<i64>,
    /// Fatura de cartão de crédito (parcelas de compra no cartão).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_invoice_id: Option<i64>,
    #[serde(default)]
    pub installment_no: i64,
    #[serde(default)]
    pub installment_total: i64,
    #[serde(default)]
    pub recurrence_id: String,
    #[serde(default)]
    pub recurrence_kind: String,
    #[serde(default)]
    pub recurrence_interval: String,
    #[serde(default)]
    pub updated_at: String,
}

impl Title {
    pub fn validate(&self) -> CoreResult<()> {
        if self.amount <= 0 {
            return Err(CoreError::InvalidField {
                campo: "valor do título",
                valor: self.amount.to_string(),
            });
        }
        if !self.due_date.is_valid() {
            return Err(CoreError::InvalidDate(self.due_date.to_string()));
        }
        if self.paid_amount < 0 || self.paid_amount > self.amount {
            return Err(CoreError::InvalidField {
                campo: "valor pago",
                valor: self.paid_amount.to_string(),
            });
        }
        if self.installment_total > 0
            && !(1..=self.installment_total).contains(&self.installment_no)
        {
            return Err(CoreError::InvalidField {
                campo: "parcela",
                valor: format!("{}/{}", self.installment_no, self.installment_total),
            });
        }
        Ok(())
    }

    /// Saldo restante (centavos), nunca negativo.
    pub fn remaining(&self) -> i64 {
        (self.amount - self.paid_amount.max(0)).max(0)
    }

    /// Aplica baixa de `payment_cents` (limitada ao restante) e devolve o
    /// novo status. A baixa contábil (criar a transação) é responsabilidade
    /// do chamador — aqui só a regra pura de status.
    pub fn apply_payment(
        &mut self,
        payment_cents: i64,
        paid_date: &str,
    ) -> CoreResult<TitleStatus> {
        if payment_cents <= 0 {
            return Err(CoreError::InvalidField {
                campo: "valor pago",
                valor: payment_cents.to_string(),
            });
        }
        if self.status == TitleStatus::Cancelled {
            return Err(CoreError::InvalidField {
                campo: "título cancelado",
                valor: self.status.as_str().to_string(),
            });
        }
        let applied = payment_cents.min(self.remaining());
        self.paid_amount += applied;
        if !paid_date.is_empty() {
            self.paid_date = paid_date.to_string();
        }
        self.status = if self.paid_amount >= self.amount {
            TitleStatus::Paid
        } else if self.paid_amount > 0 {
            TitleStatus::Partial
        } else {
            TitleStatus::Open
        };
        Ok(self.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title() -> Title {
        Title {
            id: None,
            title_type: TitleType::Payable,
            description: "ALUGUEL".to_string(),
            amount: 150_000,
            due_date: IsoDate::parse("2026-12-10").unwrap(),
            status: TitleStatus::Open,
            account_id: None,
            category_id: None,
            cost_center_id: None,
            notes: String::new(),
            paid_date: String::new(),
            paid_amount: 0,
            favorecido: String::new(),
            favorecido_id: None,
            invoice_id: None,
            card_invoice_id: None,
            installment_no: 1,
            installment_total: 1,
            recurrence_id: String::new(),
            recurrence_kind: String::new(),
            recurrence_interval: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn partial_then_full_payment() {
        let mut t = title();
        assert_eq!(t.remaining(), 150_000);
        assert_eq!(
            t.apply_payment(50_000, "2026-12-05").unwrap(),
            TitleStatus::Partial
        );
        assert_eq!(t.remaining(), 100_000);
        // Pagamento maior que o restante é limitado.
        assert_eq!(
            t.apply_payment(999_999, "2026-12-06").unwrap(),
            TitleStatus::Paid
        );
        assert_eq!(t.paid_amount, 150_000);
        assert_eq!(t.remaining(), 0);
    }

    #[test]
    fn rejects_invalid_payment_and_cancelled() {
        let mut t = title();
        assert!(t.apply_payment(0, "").is_err());
        t.status = TitleStatus::Cancelled;
        assert!(t.apply_payment(1_000, "").is_err());
    }

    #[test]
    fn validates_amount() {
        let mut t = title();
        t.amount = 0;
        assert!(t.validate().is_err());
    }
}
