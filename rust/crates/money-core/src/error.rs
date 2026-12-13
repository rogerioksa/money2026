//! Erros de domínio (mensagens em pt-BR, estáveis para a UI).

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    #[error("valor monetário inválido: {0}")]
    InvalidMoney(String),
    #[error("data inválida: {0}")]
    InvalidDate(String),
    #[error("valor zero não é permitido")]
    ZeroAmount,
    #[error("transferência para a mesma conta")]
    TransferToSameAccount,
    #[error("transferência não pode ter categoria ou splits")]
    TransferWithCategory,
    #[error("use categoria ou splits, não ambos")]
    CategoryAndSplits,
    #[error("categoria repetida nos splits")]
    DuplicateSplitCategory,
    #[error("splits não somam o valor da transação")]
    SplitsDoNotSum,
    #[error("campo obrigatório ausente: {0}")]
    MissingField(&'static str),
    #[error("valor inválido para {campo}: {valor}")]
    InvalidField { campo: &'static str, valor: String },
    #[error("linha digitável inválida: {0}")]
    InvalidBoletoLine(String),
    #[error("chave Pix é obrigatória")]
    PixKeyRequired,
    #[error("valor do Pix deve ser positivo")]
    PixAmountNotPositive,
}

pub type CoreResult<T> = Result<T, CoreError>;
