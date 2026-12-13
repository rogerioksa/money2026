//! Erros da camada de persistência.

use money_core::CoreError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("erro de domínio: {0}")]
    Core(#[from] CoreError),
    #[error("erro SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("registro não encontrado: {0}")]
    NotFound(String),
    #[error("regra de negócio: {0}")]
    Business(String),
    #[error("erro de serialização: {0}")]
    Serialization(String),
}

impl serde::Serialize for DbError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

pub type DbResult<T> = Result<T, DbError>;
