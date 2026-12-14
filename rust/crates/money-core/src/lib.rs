//! Money 2026 — núcleo de domínio puro em Rust.
//!
//! Sem I/O, sem framework: apenas regras (dinheiro em centavos, datas ISO,
//! invariantes de transação/título, Pix, boleto e tabelas fiscais), portadas
//! do domínio Python com paridade de testes. Este crate é compartilhado
//! pelo app desktop e pelo app mobile (Tauri) e pode ser reutilizado por
//! qualquer outra casca (CLI, web) sem retrabalho.

pub mod account;
pub mod boleto;
pub mod budget;
pub mod business;
pub mod calendar;
pub mod card;
pub mod category;
pub mod cnpj;
pub mod date;
pub mod error;
pub mod importer;
pub mod invest;
pub mod money;
pub mod nfe;
pub mod pix;
pub mod tax;
pub mod title;
pub mod transaction;

pub use account::{Account, AccountType};
pub use boleto::{parse_boleto_line, Boleto};
pub use budget::monthly_share;
pub use business::{
    format_qty_milli, line_total_cents, parse_qty_milli, CatalogItem, Favorecido, Invoice,
    InvoiceItem, InvoiceItemSpec, TimeEntry,
};
pub use calendar::{easter_sunday, is_business_day, national_holidays, next_business_day};
pub use card::{cycle_for, cycle_for_parcel, due_for_cycle, installment_amounts};
pub use category::{rollup_totals, Category, CategoryKind, DEFAULT_CATEGORIES};
pub use cnpj::{
    extract_cnae_codes, format_cnae, infer_activity, normalize_cnae_code, normalize_cnpj,
    parse_brasilapi_json, validate_cnpj, ActivityCheck, CnpjData, SecondaryCnae,
};
pub use date::IsoDate;
pub use error::{CoreError, CoreResult};
pub use importer::{
    parse_csv, parse_ofx, parse_pasted_text, parse_pasted_text_with_year, parse_qif,
    parse_statement, parse_statement_with_year, pasted_reference_year, ImportedTransaction,
};
pub use invest::{
    compute_position, quote_symbol, InvestmentAsset, InvestmentEvent, InvestmentLot, Position,
};
pub use money::{format_brl, format_brl_with_symbol, parse_brl};
pub use nfe::{
    access_key_check_digit, nfe_warnings, parse_nfe_xml, validate_access_key, NfeData,
    NfeDuplicate, NfeItem,
};
pub use pix::{build_pix_payload, crc16_ccitt, sanitize_txid};
pub use tax::{carna_leao_tax, das_mei, CarnaLeaoTax, DasMei};
pub use title::{Title, TitleStatus, TitleType};
pub use transaction::{Split, Transaction};

/// Versão do núcleo Rust (contrato com as cascas desktop/mobile).
pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
