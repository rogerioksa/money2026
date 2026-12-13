//! Persistência SQLite compartilhada (desktop e mobile).
//!
//! O schema criado aqui é **compatível** com o banco do app Python atual
//! (mesmas tabelas/colunas das entidades do núcleo), então um banco
//! `money99.sqlite` existente pode ser aberto pela casca Rust. Migrações
//! são aditivas (`CREATE TABLE IF NOT EXISTS` + colunas novas via
//! `ALTER TABLE` protegido) e a versão é gravada em `PRAGMA user_version`.

mod error;
mod repository;
mod schema;

pub use error::{DbError, DbResult};
pub use repository::{legacy_database_candidates, migrate_legacy_database, Db};
pub use repository::{
    AccountRow, AllocationLine, BackupInfo, Balances, BudgetLine, CadernoEntry, CadernoLine,
    CardInvoiceRow, CardInvoiceSummary, CardPurchaseInput, CardTitleLine, CatalogItemRow,
    CategoryRow, CustomerStatement, FavorecidoRow, ImportCommitItem, ImportCommitResult,
    InvestmentAssetRow, InvestmentEventRow, InvestmentPositionRow, InvoiceHeader, InvoiceRow,
    MeiCaderno, MeiMonthLine, MeiReport, NfeImportResult, PortfolioSummary, ProfileInput,
    ProfileRow, ReconcileSessionRow, ReconciliationSummary, SessionSummary, StatementTotals,
    TitleRow, TransactionRow,
};

/// Versão do schema SQLite gerenciado pela camada Rust.
pub const SCHEMA_VERSION: i64 = 10;
