//! Repositório sobre rusqlite: perfis, contas, categorias, transações
//! (com splits atômicos) e títulos (baixa por conciliação).
//!
//! Regras puras vêm de `money-core`; aqui só há persistência e invariantes
//! relacionais (escopo por `profile_id`, trava de conciliação fechada).

use crate::error::{DbError, DbResult};
use crate::schema;
use chrono::Local;
use money_core::{
    format_qty_milli, parse_qty_milli, CatalogItem, Category, CategoryKind, Favorecido, Invoice,
    InvoiceItem, InvoiceItemSpec, IsoDate, NfeData, NfeItem, Split, TimeEntry, Title, TitleStatus,
    TitleType, Transaction, DEFAULT_CATEGORIES,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

pub fn now_stamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Normaliza texto de conteúdo como o app atual (maiúsculas na gravação).
fn norm(text: &str) -> String {
    text.trim().to_uppercase()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub salt: String,
}

const PASSWORD_ITERATIONS: u32 = 200_000;

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], iterations: u32, out_len: usize) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    type HmacSha256 = Hmac<Sha256>;
    let mut result = vec![0u8; out_len];
    let mut block_index: u32 = 1;
    let mut offset = 0usize;
    while offset < out_len {
        let mut mac = HmacSha256::new_from_slice(password).expect("hmac aceita qualquer chave");
        mac.update(salt);
        mac.update(&block_index.to_be_bytes());
        let mut u = mac.finalize().into_bytes();
        let chunk_len = (out_len - offset).min(u.len());
        for (i, byte) in u.iter().take(chunk_len).enumerate() {
            result[offset + i] ^= byte;
        }
        for _ in 1..iterations {
            let mut mac = HmacSha256::new_from_slice(password).expect("hmac aceita qualquer chave");
            mac.update(&u);
            u = mac.finalize().into_bytes();
            for (i, byte) in u.iter().take(chunk_len).enumerate() {
                result[offset + i] ^= byte;
            }
        }
        offset += chunk_len;
        block_index += 1;
    }
    result
}

fn hash_password(password: &str) -> (String, String) {
    use rand::RngCore;
    let mut salt_bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut salt_bytes);
    let salt = hex_encode(&salt_bytes);
    let digest = pbkdf2_sha256(
        password.as_bytes(),
        salt.as_bytes(),
        PASSWORD_ITERATIONS,
        32,
    );
    (
        format!(
            "pbkdf2_sha256${PASSWORD_ITERATIONS}${}",
            hex_encode(&digest)
        ),
        salt,
    )
}

fn verify_password(password: &str, stored_hash: &str, salt: &str) -> bool {
    let mut parts = stored_hash.split('$');
    let (Some(algo), Some(iterations), Some(expected)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if algo != "pbkdf2_sha256" || parts.next().is_some() {
        return false;
    }
    let Ok(iterations) = iterations.parse::<u32>() else {
        return false;
    };
    let digest = pbkdf2_sha256(password.as_bytes(), salt.as_bytes(), iterations, 32);
    let actual = hex_encode(&digest);
    // Compara em tempo constante (tamanhos iguais na pratica).
    let (a, b) = (actual.as_bytes(), expected.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn map_user(row: &Row<'_>) -> rusqlite::Result<UserRow> {
    Ok(UserRow {
        id: row.get(0)?,
        username: row.get(1)?,
        password_hash: row.get(2)?,
        salt: row.get(3)?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub cnpj: String,
    pub legal_name: String,
    pub trade_name: String,
    pub opened_on: String,
    pub annual_limit: i64,
    pub activity: String,
    pub active: bool,
}

/// Entrada completa de cadastro/edição de perfil (pessoal ou MEI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ProfileInput {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub cnpj: String,
    #[serde(default)]
    pub legal_name: String,
    #[serde(default)]
    pub trade_name: String,
    #[serde(default)]
    pub opened_on: String,
    #[serde(default)]
    pub annual_limit: i64,
    #[serde(default)]
    pub activities: Vec<String>,
}

impl Default for ProfileInput {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: "personal".to_string(),
            cnpj: String::new(),
            legal_name: String::new(),
            trade_name: String::new(),
            opened_on: String::new(),
            annual_limit: 0,
            activities: vec!["servicos".to_string()],
        }
    }
}

fn normalize_activities(activities: &[String]) -> Vec<String> {
    let known = ["comercio", "industria", "servicos"];
    let mut out: Vec<String> = Vec::new();
    for item in activities {
        let value = item.trim().to_lowercase();
        if known.contains(&value.as_str()) && !out.contains(&value) {
            out.push(value);
        }
    }
    if out.is_empty() {
        out.push("servicos".to_string());
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeiMonthLine {
    pub month: u32,
    pub key: String,
    pub revenue: i64,
    pub expense: i64,
    pub result: i64,
    pub inflow: i64,
    pub outflow: i64,
    pub net: i64,
    pub cumulative: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeiReport {
    pub year: i32,
    pub months: Vec<MeiMonthLine>,
    pub revenue_total: i64,
    pub expense_total: i64,
    pub result_total: i64,
    pub inflow_total: i64,
    pub outflow_total: i64,
    pub net_total: i64,
    pub annual_limit: i64,
    pub limit_used_pct: i64,
    pub limit_remaining: i64,
    pub limit_exceeded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CadernoLine {
    pub number: u32,
    pub label: String,
    pub amount: i64,
    pub total: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CadernoEntry {
    pub date: String,
    pub description: String,
    pub amount: i64,
    pub doc_issued: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CadernoDay {
    pub day: u32,
    pub sales: i64,
    pub expenses: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeiCaderno {
    pub year: i32,
    pub month: u32,
    pub month_key: String,
    pub month_name: String,
    pub period_label: String,
    pub activities: Vec<String>,
    pub activity_label: String,
    pub lines: Vec<CadernoLine>,
    pub sales: Vec<CadernoEntry>,
    pub expenses: Vec<CadernoEntry>,
    pub sales_total: i64,
    pub sales_with_doc: i64,
    pub sales_without_doc: i64,
    pub expenses_total: i64,
    pub profit: i64,
    pub daily: Vec<CadernoDay>,
    pub daily_sales: i64,
    pub daily_expenses: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub name: String,
    #[serde(rename = "type")]
    pub account_type: String,
    pub initial_balance: i64,
    pub active: bool,
    pub credit_limit: i64,
    pub closing_day: Option<u32>,
    pub due_day: Option<u32>,
    pub loan_monthly_rate: String,
    pub loan_min_payment: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct ImportCommitItem {
    pub date: IsoDate,
    pub amount: i64,
    pub description: String,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub category_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportCommitResult {
    pub imported: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReconcileSessionRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub account_id: i64,
    pub statement_date: String,
    pub statement_balance: i64,
    pub status: String,
    pub created_at: String,
    pub closed_at: String,
}

/// Resumo da sessão (mesmos campos do resumo do app Python).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionSummary {
    pub id: i64,
    pub account_id: i64,
    pub statement_date: String,
    pub statement_balance: i64,
    pub status: String,
    pub created_at: String,
    pub closed_at: String,
    pub reconciled_total_up_to: i64,
    pub pending_count_up_to: i64,
    pub pending_total_up_to: i64,
    pub difference: i64,
}

/// Resumo geral de conciliação da conta (sem sessão).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReconciliationSummary {
    pub account_id: i64,
    pub balance: i64,
    pub reconciled_total: i64,
    pub pending_count: i64,
    pub pending_total: i64,
    pub difference: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Balances {
    pub balance: i64,
    pub future: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub parent_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransactionRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub date: String,
    pub description: String,
    pub account_id: i64,
    pub amount: i64,
    pub category_id: Option<i64>,
    pub transfer_account_id: Option<i64>,
    pub cost_center_id: Option<i64>,
    pub splits: Vec<Split>,
    pub notes: String,
    pub reconciled: bool,
    pub doc_issued: bool,
    pub title_id: Option<i64>,
    pub external_id: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TitleRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    #[serde(rename = "type")]
    pub title_type: String,
    pub description: String,
    pub amount: i64,
    pub due_date: String,
    pub status: String,
    pub account_id: Option<i64>,
    pub category_id: Option<i64>,
    pub cost_center_id: Option<i64>,
    pub notes: String,
    pub paid_date: String,
    pub paid_amount: i64,
    pub favorecido: String,
    pub favorecido_id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub updated_at: String,
    pub nfe_key: String,
    pub card_invoice_id: Option<i64>,
    pub installment_no: i64,
    pub installment_total: i64,
    pub recurrence_id: String,
    pub recurrence_kind: String,
    pub recurrence_interval: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NfeImportResult {
    pub favorecido_id: i64,
    pub favorecido_created: bool,
    pub items_created: usize,
    pub items_updated: usize,
    pub titles_created: usize,
    pub total_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct CardPurchaseInput {
    pub account_id: i64,
    pub date: String,
    #[serde(default)]
    pub description: String,
    pub amount_cents: i64,
    #[serde(default = "default_one_i64")]
    pub installments: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<i64>,
}

fn default_one_i64() -> i64 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardInvoiceRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub account_id: i64,
    pub period_start: String,
    pub period_end: String,
    pub due_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardTitleLine {
    pub id: i64,
    pub description: String,
    pub amount: i64,
    pub paid_amount: i64,
    pub remaining: i64,
    pub due_date: String,
    pub status: String,
    pub installment_no: i64,
    pub installment_total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardInvoiceSummary {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub period_start: String,
    pub period_end: String,
    pub due_date: String,
    pub status: String,
    pub overdue: bool,
    pub total_amount: i64,
    pub paid_amount: i64,
    pub remaining_amount: i64,
    pub titles: Vec<CardTitleLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InvestmentAssetRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub ticker: String,
    pub name: String,
    pub asset_class: String,
    pub indexator: String,
    pub contracted_rate: String,
    pub current_price_cents: Option<i64>,
    pub option_type: String,
    pub underlying_ticker: String,
    pub strike_price_cents: i64,
    pub expiry_date: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InvestmentEventRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub asset_id: i64,
    pub date: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub qty_text: String,
    pub qty_milli: i64,
    pub unit_price_cents: i64,
    pub amount_cents: i64,
    pub external_id: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InvestmentPositionRow {
    pub asset_id: i64,
    pub ticker: String,
    pub name: String,
    pub asset_class: String,
    pub indexator: String,
    pub current_price_cents: Option<i64>,
    pub option_type: String,
    pub underlying_ticker: String,
    pub strike_price_cents: i64,
    pub expiry_date: String,
    pub qty_milli: i64,
    pub avg_cost_milli_cents: i64,
    pub cost_basis_cents: i64,
    pub market_value_cents: Option<i64>,
    pub unrealized_gain_cents: Option<i64>,
    pub realized_gain_cents: i64,
    pub income_cents: i64,
    pub market_is_cost: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AllocationLine {
    pub asset_class: String,
    pub market_value_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PortfolioSummary {
    pub total_cost_cents: i64,
    pub total_market_cents: i64,
    pub total_unrealized_cents: i64,
    pub total_realized_cents: i64,
    pub total_income_cents: i64,
    pub allocation: Vec<AllocationLine>,
    pub positions: Vec<InvestmentPositionRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BudgetLine {
    pub category_id: i64,
    pub name: String,
    pub kind: String,
    pub planned: i64,
    pub actual: i64,
    pub remaining: i64,
    pub annual_planned: i64,
    pub annual_actual: i64,
    pub annual_remaining: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupInfo {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FavorecidoRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub document: String,
    pub phone: String,
    pub email: String,
    pub notes: String,
    pub active: bool,
    pub payment_terms_days: i64,
    pub credit_limit: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogItemRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub unit_price: i64,
    pub unit: String,
    pub description: String,
    pub tax_code: String,
    pub cnae_code: String,
    pub service_code: String,
    pub lc116_item: String,
    pub nbs_code: String,
    pub iss_rate_bp: i64,
    pub ncm: String,
    pub cest: String,
    pub cfop: String,
    pub tax_regime_code: String,
    pub tax_origin: String,
    pub icms_rate_bp: i64,
    pub ipi_rate_bp: i64,
    pub pis_rate_bp: i64,
    pub cofins_rate_bp: i64,
    pub gtin: String,
    pub sku: String,
    pub iss_exigibility: String,
    pub service_municipality_code: String,
    pub pis_cst: String,
    pub cofins_cst: String,
    pub c_class_trib: String,
    pub ibs_rate_bp: i64,
    pub cbs_rate_bp: i64,
    pub cst_ibs_cbs: String,
    pub ibs_uf_rate_bp: i64,
    pub ibs_mun_rate_bp: i64,
    pub ibs_cbs_bc_reduction_bp: i64,
    pub ibs_cbs_aliquot_reduction_bp: i64,
    pub ibs_cbs_presumed_credit_code: String,
    pub ibs_cbs_presumed_credit_bp: i64,
    pub stock_qty: String,
    pub min_stock: String,
    pub active: bool,
    pub low_stock: bool,
}

fn default_doc_kind() -> String {
    "invoice".to_string()
}

/// Cabeçalho de fatura (criação/edição de rascunho).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct InvoiceHeader {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorecido_id: Option<i64>,
    #[serde(default)]
    pub issue_date: String,
    #[serde(default)]
    pub due_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_center_id: Option<i64>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pix_key: String,
    #[serde(default)]
    pub discount_amount: i64,
    /// "invoice" (fatura) ou "quote" (orçamento pendente de aprovação).
    #[serde(default = "default_doc_kind")]
    pub doc_kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InvoiceRow {
    pub id: i64,
    pub profile_id: Option<i64>,
    pub favorecido_id: Option<i64>,
    pub issue_date: String,
    pub due_date: String,
    pub status: String,
    pub stored_status: String,
    pub doc_kind: String,
    pub account_id: Option<i64>,
    pub category_id: Option<i64>,
    pub cost_center_id: Option<i64>,
    pub notes: String,
    pub pix_key: String,
    pub discount_amount: i64,
    pub subtotal_amount: i64,
    pub total_amount: i64,
    pub title_id: Option<i64>,
    pub items: Vec<money_core::InvoiceItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatementTotals {
    pub receivable_open: i64,
    pub payable_open: i64,
    pub overdue_receivable: i64,
    pub overdue_payable: i64,
    pub open_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CustomerStatement {
    pub favorecido: FavorecidoRow,
    pub titles: Vec<TitleRow>,
    pub invoices: Vec<InvoiceRow>,
    pub totals: StatementTotals,
}

pub struct Db {
    conn: Connection,
    path: Option<std::path::PathBuf>,
}

/// Caminhos prováveis do banco do app legado em Python (`money99.sqlite`),
/// na mesma ordem de preferência de `data_path.py`: `./data`, pasta do
/// executável (`data/`) e `%APPDATA%/Money99`.
pub fn legacy_database_candidates(
    cwd: &std::path::Path,
    exe_dir: Option<&std::path::Path>,
    appdata: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let mut result = vec![cwd.join("data").join("money99.sqlite")];
    if let Some(dir) = exe_dir {
        result.push(dir.join("data").join("money99.sqlite"));
    }
    if let Some(dir) = appdata {
        result.push(dir.join("Money99").join("money99.sqlite"));
    }
    result
}

fn is_sqlite_file(path: &std::path::Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 16];
    file.read_exact(&mut header).is_ok() && &header == b"SQLite format 3\0"
}

/// Migração automática de primeiro uso: se o banco atual (`money2026.sqlite`)
/// ainda não existe (ou está vazio), copia o primeiro banco legado válido
/// encontrado (via `VACUUM INTO`, sem tocar no arquivo original) para o
/// destino. Nunca sobrescreve um banco existente com dados.
/// Retorna `true` quando migrou.
pub fn migrate_legacy_database(
    dest: &std::path::Path,
    candidates: &[std::path::PathBuf],
) -> DbResult<bool> {
    if let Ok(meta) = std::fs::metadata(dest) {
        if meta.len() > 0 {
            return Ok(false);
        }
        std::fs::remove_file(dest)?;
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    for candidate in candidates {
        if candidate == dest || !candidate.is_file() || !is_sqlite_file(candidate) {
            continue;
        }
        let src =
            Connection::open_with_flags(candidate, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let target = dest.display().to_string().replace('\'', "''");
        src.execute(&format!("VACUUM INTO '{target}'"), [])?;
        return Ok(true);
    }
    Ok(false)
}

impl Db {
    pub fn open(path: &str) -> DbResult<Self> {
        let conn = Connection::open(path)?;
        Self::finish(conn, Some(std::path::PathBuf::from(path)))
    }

    pub fn open_in_memory() -> DbResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::finish(conn, None)
    }

    fn finish(conn: Connection, path: Option<std::path::PathBuf>) -> DbResult<Self> {
        schema::apply_pragmas(&conn)?;
        schema::init_schema(&conn)?;
        Ok(Self { conn, path })
    }

    pub fn database_path(&self) -> Option<&std::path::Path> {
        self.path.as_deref()
    }

    fn backups_dir(&self) -> DbResult<std::path::PathBuf> {
        let db_path = self
            .path
            .as_ref()
            .ok_or_else(|| DbError::Business("banco em memória não tem pasta de backups".into()))?;
        let dir = db_path
            .parent()
            .map(|parent| parent.join("backups"))
            .unwrap_or_else(|| std::path::PathBuf::from("backups"));
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn backup_info(path: &std::path::Path) -> DbResult<BackupInfo> {
        let metadata = std::fs::metadata(path)?;
        let created_at = metadata
            .modified()
            .ok()
            .map(|when| {
                let dt: chrono::DateTime<Local> = when.into();
                dt.format("%Y-%m-%d %H:%M:%S").to_string()
            })
            .unwrap_or_default();
        Ok(BackupInfo {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path.display().to_string(),
            size_bytes: metadata.len(),
            created_at,
        })
    }

    fn write_backup_file(&self, dest: &std::path::Path) -> DbResult<()> {
        if dest.exists() {
            std::fs::remove_file(dest)?;
        }
        let mut dest_conn = Connection::open(dest)?;
        let backup = rusqlite::backup::Backup::new(&self.conn, &mut dest_conn)?;
        backup.run_to_completion(10, std::time::Duration::from_millis(100), None)?;
        Ok(())
    }

    fn create_backup_named(&self, suffix: &str) -> DbResult<BackupInfo> {
        let dir = self.backups_dir()?;
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let base = if suffix.is_empty() {
            format!("money2026-{stamp}")
        } else {
            format!("money2026-{stamp}-{suffix}")
        };
        let mut candidate = dir.join(format!("{base}.sqlite"));
        let mut counter = 2u32;
        while candidate.exists() {
            candidate = dir.join(format!("{base}-{counter}.sqlite"));
            counter += 1;
        }
        self.write_backup_file(&candidate)?;
        Self::backup_info(&candidate)
    }

    /// Backup consistente do banco atual (API de backup do SQLite).
    pub fn create_backup(&self) -> DbResult<BackupInfo> {
        self.create_backup_named("")
    }

    pub fn list_backups(&self) -> DbResult<Vec<BackupInfo>> {
        let dir = self.backups_dir()?;
        let mut infos = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().map(|ext| ext == "sqlite").unwrap_or(false) {
                infos.push(Self::backup_info(&path)?);
            }
        }
        infos.sort_by(|a, b| b.name.cmp(&a.name));
        Ok(infos)
    }

    /// Restaura um backup da pasta de backups: valida integridade/tabelas,
    /// cria um backup pré-restauração automático e copia as páginas para
    /// a conexão atual (sem trocar o arquivo do banco em uso).
    pub fn restore_backup(&mut self, name: &str) -> DbResult<BackupInfo> {
        if std::path::Path::new(name)
            .file_name()
            .map(|n| n.to_string_lossy())
            != Some(name.into())
            || !name.ends_with(".sqlite")
        {
            return Err(DbError::Business("nome de backup inválido".into()));
        }
        let dir = self.backups_dir()?;
        let src_path = dir.join(name);
        if !src_path.is_file() {
            return Err(DbError::NotFound(format!("backup {name} não encontrado")));
        }
        Self::validate_backup_file(&src_path)?;
        let pre_restore = self.create_backup_named("pre-restore")?;
        let src_conn =
            Connection::open_with_flags(&src_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        {
            let backup = rusqlite::backup::Backup::new(&src_conn, &mut self.conn)?;
            backup.run_to_completion(10, std::time::Duration::from_millis(100), None)?;
        }
        schema::init_schema(&self.conn)?;
        Ok(pre_restore)
    }

    fn validate_backup_file(path: &std::path::Path) -> DbResult<()> {
        let header_ok = std::fs::read(path)
            .map(|bytes| bytes.starts_with(b"SQLite format 3\0"))
            .unwrap_or(false);
        if !header_ok {
            return Err(DbError::Business(
                "o arquivo não é um banco SQLite válido".into(),
            ));
        }
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let check: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if check != "ok" {
            return Err(DbError::Business("o backup está corrompido".into()));
        }
        let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
        let tables: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for required in ["profiles", "accounts", "categories", "transactions"] {
            if !tables.iter().any(|name| name == required) {
                return Err(DbError::Business(format!(
                    "backup inválido: tabela ausente ({required})"
                )));
            }
        }
        Ok(())
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    // ---------- perfis ----------

    pub fn create_profile(
        &mut self,
        name: &str,
        kind: &str,
        annual_limit: i64,
    ) -> DbResult<ProfileRow> {
        self.create_profile_full(&ProfileInput {
            name: name.to_string(),
            kind: kind.to_string(),
            annual_limit,
            ..ProfileInput::default()
        })
    }

    pub fn create_profile_full(&mut self, input: &ProfileInput) -> DbResult<ProfileRow> {
        if input.kind != "personal" && input.kind != "business" {
            return Err(DbError::Business(format!(
                "kind de perfil inválido: {}",
                input.kind
            )));
        }
        let activities = normalize_activities(&input.activities);
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO profiles (name, kind, cnpj, legal_name, trade_name, opened_on, annual_limit, activity, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            params![
                norm(&input.name),
                input.kind,
                norm(&input.cnpj),
                norm(&input.legal_name),
                norm(&input.trade_name),
                input.opened_on,
                input.annual_limit,
                activities.join(","),
            ],
        )?;
        let id = tx.last_insert_rowid();
        for (cat_name, cat_kind) in DEFAULT_CATEGORIES {
            tx.execute(
                "INSERT INTO categories (profile_id, name, kind, parent_id) VALUES (?1, ?2, ?3, NULL)",
                params![id, cat_name.to_uppercase(), cat_kind.as_str()],
            )?;
        }
        tx.commit()?;
        self.get_profile(id)
    }

    pub fn update_profile(&self, profile_id: i64, input: &ProfileInput) -> DbResult<ProfileRow> {
        self.get_profile(profile_id)?;
        if input.kind != "personal" && input.kind != "business" {
            return Err(DbError::Business(format!(
                "kind de perfil inválido: {}",
                input.kind
            )));
        }
        let activities = normalize_activities(&input.activities);
        self.conn.execute(
            "UPDATE profiles SET name = ?1, kind = ?2, cnpj = ?3, legal_name = ?4,
             trade_name = ?5, opened_on = ?6, annual_limit = ?7, activity = ?8 WHERE id = ?9",
            params![
                norm(&input.name),
                input.kind,
                norm(&input.cnpj),
                norm(&input.legal_name),
                norm(&input.trade_name),
                input.opened_on,
                input.annual_limit,
                activities.join(","),
                profile_id,
            ],
        )?;
        self.get_profile(profile_id)
    }

    fn profile_activities(&self, profile_id: i64) -> DbResult<Vec<String>> {
        let profile = self.get_profile(profile_id)?;
        let parsed = profile
            .activity
            .split(',')
            .map(|part| part.trim().to_lowercase())
            .collect::<Vec<_>>();
        Ok(normalize_activities(&parsed))
    }

    /// Relatório mensal/anual do MEI (faturamento por categoria, fluxo e limite).
    pub fn mei_monthly_report(&self, profile_id: i64, year: i32) -> DbResult<MeiReport> {
        let profile = self.get_profile(profile_id)?;
        let categories = self.list_categories(Some(profile_id), None)?;
        let kind_by_id: std::collections::HashMap<i64, String> = categories
            .iter()
            .map(|cat| (cat.id, cat.kind.clone()))
            .collect();
        let txns = self.list_transactions(Some(profile_id), None, None, None)?;

        let mut months: Vec<MeiMonthLine> = (1..=12u32)
            .map(|month| MeiMonthLine {
                month,
                key: format!("{year}-{month:02}"),
                revenue: 0,
                expense: 0,
                result: 0,
                inflow: 0,
                outflow: 0,
                net: 0,
                cumulative: 0,
            })
            .collect();
        for txn in &txns {
            let Ok(parsed) = IsoDate::parse(&txn.date) else {
                continue;
            };
            if parsed.year != year {
                continue;
            }
            let idx = (parsed.month - 1) as usize;
            if txn.transfer_account_id.is_none() {
                let (mut revenue, mut expense) = (0i64, 0i64);
                if !txn.splits.is_empty() {
                    for split in &txn.splits {
                        match kind_by_id.get(&split.category_id).map(|s| s.as_str()) {
                            Some("income") => revenue += split.amount,
                            Some("expense") => expense += split.amount.abs(),
                            _ => {}
                        }
                    }
                } else if let Some(cat_id) = txn.category_id {
                    match kind_by_id.get(&cat_id).map(|s| s.as_str()) {
                        Some("income") => revenue = txn.amount,
                        Some("expense") => expense = txn.amount.abs(),
                        _ => {}
                    }
                }
                months[idx].revenue += revenue;
                months[idx].expense += expense;
                if txn.amount >= 0 {
                    months[idx].inflow += txn.amount;
                } else {
                    months[idx].outflow += -txn.amount;
                }
            }
        }
        let mut cumulative = 0i64;
        let (mut revenue_total, mut expense_total, mut inflow_total, mut outflow_total) =
            (0i64, 0i64, 0i64, 0i64);
        for line in &mut months {
            line.result = line.revenue - line.expense;
            line.net = line.inflow - line.outflow;
            cumulative += line.net;
            line.cumulative = cumulative;
            revenue_total += line.revenue;
            expense_total += line.expense;
            inflow_total += line.inflow;
            outflow_total += line.outflow;
        }
        let annual_limit = profile.annual_limit;
        Ok(MeiReport {
            year,
            limit_used_pct: if annual_limit > 0 {
                revenue_total * 100 / annual_limit
            } else {
                0
            },
            limit_remaining: annual_limit - revenue_total,
            limit_exceeded: annual_limit > 0 && revenue_total > annual_limit,
            result_total: revenue_total - expense_total,
            net_total: inflow_total - outflow_total,
            revenue_total,
            expense_total,
            inflow_total,
            outflow_total,
            annual_limit,
            months,
        })
    }

    /// Caderno do MEI do mês (linhas por atividade, vendas com/sem documento).
    pub fn mei_monthly_caderno(
        &self,
        profile_id: i64,
        year: i32,
        month: u32,
    ) -> DbResult<MeiCaderno> {
        if !(1..=12).contains(&month) {
            return Err(DbError::Business("mês inválido".into()));
        }
        let activities = self.profile_activities(profile_id)?;
        let categories = self.list_categories(Some(profile_id), None)?;
        let kind_by_id: std::collections::HashMap<i64, String> = categories
            .iter()
            .map(|cat| (cat.id, cat.kind.clone()))
            .collect();
        let key = format!("{year}-{month:02}");
        let last_day = money_core::date::days_in_month(year, month);
        let mut daily: Vec<CadernoDay> = (1..=last_day)
            .map(|day| CadernoDay {
                day,
                sales: 0,
                expenses: 0,
            })
            .collect();
        let mut sales: Vec<CadernoEntry> = Vec::new();
        let mut expenses: Vec<CadernoEntry> = Vec::new();

        let start = format!("{key}-01");
        let end = format!("{key}-{last_day:02}");
        for txn in self.list_transactions(Some(profile_id), None, Some(&start), Some(&end))? {
            if txn.transfer_account_id.is_some() {
                continue;
            }
            let (mut income, mut expense) = (0i64, 0i64);
            if !txn.splits.is_empty() {
                for split in &txn.splits {
                    match kind_by_id.get(&split.category_id).map(|s| s.as_str()) {
                        Some("income") => income += split.amount,
                        Some("expense") => expense += split.amount.abs(),
                        _ => {}
                    }
                }
            } else if let Some(cat_id) = txn.category_id {
                match kind_by_id.get(&cat_id).map(|s| s.as_str()) {
                    Some("income") => income = txn.amount,
                    Some("expense") => expense = txn.amount.abs(),
                    _ => {}
                }
            }
            let day_num = IsoDate::parse(&txn.date).map(|d| d.day).unwrap_or(0);
            if income != 0 {
                sales.push(CadernoEntry {
                    date: txn.date.clone(),
                    description: txn.description.clone(),
                    amount: income,
                    doc_issued: txn.doc_issued,
                });
                if let Some(slot) = daily.get_mut((day_num.saturating_sub(1)) as usize) {
                    slot.sales += income;
                }
            }
            if expense != 0 {
                expenses.push(CadernoEntry {
                    date: txn.date.clone(),
                    description: txn.description.clone(),
                    amount: expense,
                    doc_issued: false,
                });
                if let Some(slot) = daily.get_mut((day_num.saturating_sub(1)) as usize) {
                    slot.expenses += expense;
                }
            }
        }
        sales.sort_by(|a, b| a.date.cmp(&b.date).then(a.description.cmp(&b.description)));
        expenses.sort_by(|a, b| a.date.cmp(&b.date).then(a.description.cmp(&b.description)));
        let sales_total: i64 = sales.iter().map(|item| item.amount).sum();
        let with_doc: i64 = sales
            .iter()
            .filter(|item| item.doc_issued)
            .map(|item| item.amount)
            .sum();
        let without_doc = sales_total - with_doc;
        let expenses_total: i64 = expenses.iter().map(|item| item.amount).sum();

        const MONTH_NAMES: [&str; 12] = [
            "janeiro",
            "fevereiro",
            "março",
            "abril",
            "maio",
            "junho",
            "julho",
            "agosto",
            "setembro",
            "outubro",
            "novembro",
            "dezembro",
        ];
        let mut lines: Vec<CadernoLine> = Vec::new();
        let mut activity_labels: Vec<String> = Vec::new();
        for activity in &activities {
            let (label, line1, line2, line3, numbers): (&str, &str, &str, &str, (u32, u32, u32)) =
                match activity.as_str() {
                    "comercio" => (
                        "COMÉRCIO",
                        "Revenda de mercadorias com dispensa de emissão de documento fiscal (Vendas para Pessoa Física)",
                        "Revenda de mercadorias com documento fiscal emitido (Vendas para empresas – Pessoa Jurídica)",
                        "Total das receitas com revenda de mercadorias (1 + 2)",
                        (1, 2, 3),
                    ),
                    "industria" => (
                        "INDÚSTRIA",
                        "Venda de produtos industrializados com dispensa de emissão de documento fiscal (Vendas para Pessoa Física)",
                        "Venda de produtos industrializados com documento fiscal emitido (Vendas para empresas – Pessoa Jurídica)",
                        "Total das receitas com venda de produtos industrializados (4 + 5)",
                        (4, 5, 6),
                    ),
                    _ => (
                        "SERVIÇOS",
                        "Receita com prestação de serviços com dispensa de emissão de documento fiscal (Vendas para Pessoa Física)",
                        "Receita com prestação de serviços com documento fiscal emitido (Vendas para empresas – Pessoa Jurídica)",
                        "Total das receitas com prestação de serviços (7 + 8)",
                        (7, 8, 9),
                    ),
                };
            activity_labels.push(label.to_string());
            lines.push(CadernoLine {
                number: numbers.0,
                label: line1.to_string(),
                amount: without_doc,
                total: false,
            });
            lines.push(CadernoLine {
                number: numbers.1,
                label: line2.to_string(),
                amount: with_doc,
                total: false,
            });
            lines.push(CadernoLine {
                number: numbers.2,
                label: line3.to_string(),
                amount: sales_total,
                total: true,
            });
        }
        let daily_sales: i64 = daily.iter().map(|item| item.sales).sum();
        let daily_expenses: i64 = daily.iter().map(|item| item.expenses).sum();
        Ok(MeiCaderno {
            year,
            month,
            month_key: key,
            month_name: MONTH_NAMES[(month - 1) as usize].to_string(),
            period_label: format!("01/{month:02}/{year} a {last_day:02}/{month:02}/{year}"),
            activities: activities.clone(),
            activity_label: activity_labels.join(" / "),
            lines,
            sales,
            expenses,
            sales_total,
            sales_with_doc: with_doc,
            sales_without_doc: without_doc,
            expenses_total,
            profit: sales_total - expenses_total,
            daily,
            daily_sales,
            daily_expenses,
        })
    }

    /// CSV anual do MEI para apoio à DASN/IRPF (mesmas seções do Python).
    pub fn mei_export_csv(&self, profile_id: i64, year: i32) -> DbResult<String> {
        fn csv_safe(value: &str) -> String {
            if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                format!("'{value}")
            } else {
                value.to_string()
            }
        }
        fn money(cents: i64) -> String {
            money_core::format_brl(cents)
        }
        let report = self.mei_monthly_report(profile_id, year)?;
        let categories = self.list_categories(Some(profile_id), None)?;
        let by_id: std::collections::HashMap<i64, &CategoryRow> =
            categories.iter().map(|cat| (cat.id, cat)).collect();
        let mut revenue_totals: std::collections::HashMap<i64, i64> = Default::default();
        let mut expense_totals: std::collections::HashMap<i64, i64> = Default::default();
        let start = format!("{year}-01-01");
        let end = format!("{year}-12-31");
        for txn in self.list_transactions(Some(profile_id), None, Some(&start), Some(&end))? {
            if txn.transfer_account_id.is_some() {
                continue;
            }
            let apply =
                |cat_id: i64,
                 value: i64,
                 revenues: &mut std::collections::HashMap<i64, i64>,
                 expenses: &mut std::collections::HashMap<i64, i64>| {
                    match by_id.get(&cat_id).map(|cat| cat.kind.as_str()) {
                        Some("income") => *revenues.entry(cat_id).or_insert(0) += value,
                        Some("expense") => *expenses.entry(cat_id).or_insert(0) += value.abs(),
                        _ => {}
                    }
                };
            if !txn.splits.is_empty() {
                for split in &txn.splits {
                    apply(
                        split.category_id,
                        split.amount,
                        &mut revenue_totals,
                        &mut expense_totals,
                    );
                }
            } else if let Some(cat_id) = txn.category_id {
                apply(cat_id, txn.amount, &mut revenue_totals, &mut expense_totals);
            }
        }
        fn section_lines(
            title: &str,
            totals: &std::collections::HashMap<i64, i64>,
            by_id: &std::collections::HashMap<i64, &CategoryRow>,
        ) -> Vec<String> {
            let mut rows: Vec<(String, i64)> = totals
                .iter()
                .filter_map(|(id, total)| by_id.get(id).map(|cat| (cat.name.clone(), *total)))
                .filter(|(_, total)| *total != 0)
                .collect();
            rows.sort_by_key(|a| std::cmp::Reverse(a.1));
            let mut lines = vec![title.to_string(), "categoria;total".to_string()];
            for (name, total) in rows {
                lines.push(format!("{};{}", csv_safe(&name), money(total)));
            }
            lines
        }
        let mut lines: Vec<String> = vec![
            "competencia;receita_faturamento;despesas;lucro;entradas_financeiras;saidas_financeiras;fluxo_liquido;fluxo_acumulado".to_string()
        ];
        for month in &report.months {
            lines.push(format!(
                "{};{};{};{};{};{};{};{}",
                month.key,
                money(month.revenue),
                money(month.expense),
                money(month.result),
                money(month.inflow),
                money(month.outflow),
                money(month.net),
                money(month.cumulative)
            ));
        }
        lines.push(String::new());
        lines.push("totais".to_string());
        lines.push(format!(
            "receita_faturamento;{}",
            money(report.revenue_total)
        ));
        lines.push(format!("despesas;{}", money(report.expense_total)));
        lines.push(format!("lucro;{}", money(report.result_total)));
        lines.push(format!(
            "entradas_financeiras;{}",
            money(report.inflow_total)
        ));
        lines.push(format!(
            "saidas_financeiras;{}",
            money(report.outflow_total)
        ));
        lines.push(format!("fluxo_liquido;{}", money(report.net_total)));
        lines.push(format!("limite_anual_mei;{}", money(report.annual_limit)));
        lines.push(String::new());
        lines.extend(section_lines(
            "despesas_por_categoria",
            &expense_totals,
            &by_id,
        ));
        lines.push(String::new());
        lines.extend(section_lines(
            "receitas_por_categoria",
            &revenue_totals,
            &by_id,
        ));
        Ok(format!("\u{feff}{}\r\n", lines.join("\r\n")))
    }

    /// Gera o PDF dos relatórios (totais por categoria + aging de títulos,
    /// mesmos dados da tela Relatórios) no caminho destino.
    pub fn export_reports_pdf(
        &self,
        profile_id: Option<i64>,
        dest: &std::path::Path,
    ) -> DbResult<()> {
        let profile_name = match profile_id {
            Some(pid) => self.get_profile(pid)?.name,
            None => "Todos os perfis".to_string(),
        };
        let categories = self.list_categories(profile_id, None)?;
        let by_id: std::collections::HashMap<i64, &CategoryRow> =
            categories.iter().map(|cat| (cat.id, cat)).collect();
        let mut totals: std::collections::BTreeMap<i64, i64> = std::collections::BTreeMap::new();
        for txn in self.list_transactions(profile_id, None, None, None)? {
            if txn.transfer_account_id.is_some() {
                continue;
            }
            if !txn.splits.is_empty() {
                for split in &txn.splits {
                    *totals.entry(split.category_id).or_insert(0) += split.amount.abs();
                }
            } else if let Some(cat_id) = txn.category_id {
                *totals.entry(cat_id).or_insert(0) += txn.amount.abs();
            }
        }
        let mut rows: Vec<(String, String, i64)> = totals
            .iter()
            .filter_map(|(id, total)| {
                by_id.get(id).map(|cat| {
                    (
                        cat.name.clone(),
                        if cat.kind == "income" {
                            "Receita".to_string()
                        } else {
                            "Despesa".to_string()
                        },
                        *total,
                    )
                })
            })
            .filter(|(_, _, total)| *total != 0)
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.2));
        let income_total: i64 = rows.iter().filter(|r| r.1 == "Receita").map(|r| r.2).sum();
        let expense_total: i64 = rows.iter().filter(|r| r.1 == "Despesa").map(|r| r.2).sum();

        let today = chrono::Local::now().date_naive();
        let today_text = today.format("%d/%m/%Y").to_string();
        let labels = [
            "A vencer",
            "Vencido 1-30 dias",
            "Vencido 31-60 dias",
            "Vencido 61-90 dias",
            "Vencido ha mais de 90 dias",
        ];
        let mut buckets: Vec<(i64, i64)> = vec![(0, 0); 5];
        for title in self.list_titles(profile_id, None)? {
            if !matches!(title.status.as_str(), "open" | "partial") {
                continue;
            }
            let Ok(due) = chrono::NaiveDate::parse_from_str(&title.due_date, "%Y-%m-%d") else {
                continue;
            };
            let days = (today - due).num_days();
            let idx = if days <= 0 {
                0
            } else if days <= 30 {
                1
            } else if days <= 60 {
                2
            } else if days <= 90 {
                3
            } else {
                4
            };
            buckets[idx].0 += 1;
            buckets[idx].1 += (title.amount - title.paid_amount.max(0)).max(0);
        }

        let mut lines: Vec<PdfLine> = Vec::new();
        let mut push = |segments: Vec<(f32, String)>, size: u8, bold: bool| {
            lines.push((segments, size, bold));
        };
        push(vec![(40.0, "Money 2026 - Relatorio".to_string())], 18, true);
        push(vec![(40.0, format!("Perfil: {profile_name}"))], 11, false);
        push(vec![(40.0, format!("Gerado em {today_text}"))], 10, false);
        push(vec![], 10, false);
        push(
            vec![(40.0, "Receitas e despesas por categoria".to_string())],
            13,
            true,
        );
        push(
            vec![
                (40.0, "Categoria".to_string()),
                (330.0, "Tipo".to_string()),
                (430.0, "Total".to_string()),
            ],
            11,
            true,
        );
        if rows.is_empty() {
            push(vec![(40.0, "Sem dados no periodo.".to_string())], 11, false);
        }
        for (name, kind, total) in &rows {
            push(
                vec![
                    (40.0, name.clone()),
                    (330.0, kind.clone()),
                    (430.0, money_core::format_brl(*total)),
                ],
                11,
                false,
            );
        }
        push(vec![], 10, false);
        push(vec![(40.0, "Resumo".to_string())], 13, true);
        push(
            vec![(
                40.0,
                format!("Receitas: {}", money_core::format_brl(income_total)),
            )],
            11,
            false,
        );
        push(
            vec![(
                40.0,
                format!("Despesas: {}", money_core::format_brl(expense_total)),
            )],
            11,
            false,
        );
        push(
            vec![(
                40.0,
                format!(
                    "Resultado: {}",
                    money_core::format_brl(income_total - expense_total)
                ),
            )],
            11,
            false,
        );
        push(vec![], 10, false);
        push(
            vec![(40.0, "Vencimentos de titulos (aging)".to_string())],
            13,
            true,
        );
        push(
            vec![
                (40.0, "Faixa".to_string()),
                (260.0, "Titulos".to_string()),
                (430.0, "Total em aberto".to_string()),
            ],
            11,
            true,
        );
        for (i, (count, total)) in buckets.iter().enumerate() {
            push(
                vec![
                    (40.0, labels[i].to_string()),
                    (260.0, count.to_string()),
                    (430.0, money_core::format_brl(*total)),
                ],
                11,
                false,
            );
        }

        let bytes = build_reports_pdf(&lines);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(dest, &bytes)?;
        Ok(())
    }

    /// Remove o perfil quando ele é o único perfil não pode; perfil com
    /// contas/lançamentos/títulos também é recusado (mesma regra do legado).
    /// Categorias e sessões de conciliação do perfil são apagadas junto.
    pub fn delete_profile(&mut self, profile_id: i64) -> DbResult<()> {
        self.get_profile(profile_id)?;
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM profiles", [], |row| row.get(0))?;
        if total <= 1 {
            return Err(DbError::Business(
                "não é possível excluir o único perfil".into(),
            ));
        }
        let count_for = |sql: &str| -> DbResult<i64> {
            self.conn
                .query_row(sql, params![profile_id], |row| row.get(0))
                .map_err(DbError::from)
        };
        let accounts = count_for("SELECT COUNT(*) FROM accounts WHERE profile_id = ?1")?;
        let transactions = count_for("SELECT COUNT(*) FROM transactions WHERE profile_id = ?1")?;
        let titles = count_for("SELECT COUNT(*) FROM titles WHERE profile_id = ?1")?;
        if accounts > 0 || transactions > 0 || titles > 0 {
            return Err(DbError::Business(
                "perfil possui dados; exclua contas/lançamentos/títulos antes de remover o perfil"
                    .into(),
            ));
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM splits WHERE transaction_id IN (SELECT id FROM transactions WHERE profile_id = ?1)",
            params![profile_id],
        )?;
        tx.execute(
            "DELETE FROM transactions WHERE profile_id = ?1",
            params![profile_id],
        )?;
        tx.execute(
            "DELETE FROM titles WHERE profile_id = ?1",
            params![profile_id],
        )?;
        tx.execute(
            "DELETE FROM reconcile_sessions WHERE profile_id = ?1",
            params![profile_id],
        )?;
        tx.execute(
            "DELETE FROM categories WHERE profile_id = ?1",
            params![profile_id],
        )?;
        tx.execute(
            "DELETE FROM accounts WHERE profile_id = ?1",
            params![profile_id],
        )?;
        tx.execute("DELETE FROM profiles WHERE id = ?1", params![profile_id])?;
        tx.commit()?;
        Ok(())
    }

    // ---------- autenticação local (usuário único, teto de sessão no app) ----------

    pub fn count_users(&self) -> DbResult<i64> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))?;
        Ok(count)
    }

    pub fn first_user(&self) -> DbResult<Option<UserRow>> {
        self.conn
            .query_row(
                "SELECT id, username, password_hash, salt FROM users ORDER BY id LIMIT 1",
                [],
                map_user,
            )
            .optional()
            .map_err(DbError::from)
    }

    pub fn get_user_by_username(&self, username: &str) -> DbResult<Option<UserRow>> {
        self.conn
            .query_row(
                "SELECT id, username, password_hash, salt FROM users WHERE username = ?1 LIMIT 1",
                params![norm(username)],
                map_user,
            )
            .optional()
            .map_err(DbError::from)
    }

    pub fn create_user(&self, username: &str, password: &str) -> DbResult<UserRow> {
        if username.trim().is_empty() {
            return Err(DbError::Business("informe o usuário".to_string()));
        }
        if password.chars().count() < 6 {
            return Err(DbError::Business(
                "a senha precisa de ao menos 6 caracteres".to_string(),
            ));
        }
        if self.count_users()? > 0 {
            return Err(DbError::Business(
                "já existe um usuário cadastrado (acesso único local)".to_string(),
            ));
        }
        let (password_hash, salt) = hash_password(password);
        self.conn.execute(
            "INSERT INTO users (username, password_hash, salt) VALUES (?1, ?2, ?3)",
            params![norm(username), password_hash, salt],
        )?;
        self.get_user_by_id(self.conn.last_insert_rowid())
    }

    fn get_user_by_id(&self, user_id: i64) -> DbResult<UserRow> {
        self.conn
            .query_row(
                "SELECT id, username, password_hash, salt FROM users WHERE id = ?1",
                params![user_id],
                map_user,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("usuário {user_id} não encontrado")))
    }

    /// Redefinicao local de senha (acesso fisico ao app): substitui o hash
    /// do usuario unico. A sessao e responsabilidade da casca (auto-login).
    pub fn reset_user_password(&self, new_password: &str) -> DbResult<UserRow> {
        if new_password.chars().count() < 6 {
            return Err(DbError::Business(
                "a senha precisa de ao menos 6 caracteres".to_string(),
            ));
        }
        let user = self
            .first_user()?
            .ok_or_else(|| DbError::Business("nenhum usuário cadastrado".to_string()))?;
        let (password_hash, salt) = hash_password(new_password);
        self.conn.execute(
            "UPDATE users SET password_hash = ?1, salt = ?2 WHERE id = ?3",
            params![password_hash, salt, user.id],
        )?;
        self.get_user_by_id(user.id)
    }

    /// Troca de senha autenticada (Configurações): exige a senha atual
    /// correta antes de definir a nova. A sessão é da casca Tauri.
    pub fn change_user_password(
        &self,
        current_password: &str,
        new_password: &str,
    ) -> DbResult<UserRow> {
        if new_password.chars().count() < 6 {
            return Err(DbError::Business(
                "a senha precisa de ao menos 6 caracteres".to_string(),
            ));
        }
        let user = self
            .first_user()?
            .ok_or_else(|| DbError::Business("nenhum usuário cadastrado".to_string()))?;
        if !verify_password(current_password, &user.password_hash, &user.salt) {
            return Err(DbError::Business("senha atual inválida".to_string()));
        }
        let (password_hash, salt) = hash_password(new_password);
        self.conn.execute(
            "UPDATE users SET password_hash = ?1, salt = ?2 WHERE id = ?3",
            params![password_hash, salt, user.id],
        )?;
        self.get_user_by_id(user.id)
    }

    pub fn authenticate(&self, username: &str, password: &str) -> DbResult<Option<UserRow>> {
        let Some(user) = self.get_user_by_username(username)? else {
            return Ok(None);
        };
        if verify_password(password, &user.password_hash, &user.salt) {
            Ok(Some(user))
        } else {
            Ok(None)
        }
    }

    pub fn get_profile(&self, profile_id: i64) -> DbResult<ProfileRow> {
        self.conn
            .query_row(
                "SELECT id, name, kind, cnpj, legal_name, trade_name, opened_on, annual_limit, activity, active
                 FROM profiles WHERE id = ?1",
                params![profile_id],
                map_profile,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("perfil {profile_id} não encontrado")))
    }

    pub fn list_profiles(&self) -> DbResult<Vec<ProfileRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, kind, cnpj, legal_name, trade_name, opened_on, annual_limit, activity, active
             FROM profiles ORDER BY id",
        )?;
        let rows = stmt.query_map([], map_profile)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    // ---------- contas ----------

    pub fn create_account(
        &self,
        profile_id: Option<i64>,
        account: &money_core::Account,
    ) -> DbResult<AccountRow> {
        account.validate()?;
        self.conn.execute(
            "INSERT INTO accounts (profile_id, name, type, initial_balance, active, credit_limit, closing_day, due_day, loan_rate, loan_min_payment)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                profile_id,
                norm(&account.name),
                account.account_type.as_str(),
                account.initial_balance,
                account.active as i64,
                account.credit_limit,
                account.closing_day,
                account.due_day,
                account.loan_monthly_rate,
                account.loan_min_payment,
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.get_account(id)
    }

    pub fn get_account(&self, account_id: i64) -> DbResult<AccountRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, name, type, initial_balance, active, credit_limit, closing_day, due_day, loan_rate, loan_min_payment
                 FROM accounts WHERE id = ?1",
                params![account_id],
                map_account,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("conta {account_id} não encontrada")))
    }

    pub fn update_account(
        &self,
        account_id: i64,
        account: &money_core::Account,
    ) -> DbResult<AccountRow> {
        self.get_account(account_id)?;
        account.validate()?;
        self.conn.execute(
            "UPDATE accounts SET name = ?1, type = ?2, initial_balance = ?3, active = ?4,
             credit_limit = ?5, closing_day = ?6, due_day = ?7, loan_rate = ?8, loan_min_payment = ?9
             WHERE id = ?10",
            params![
                norm(&account.name),
                account.account_type.as_str(),
                account.initial_balance,
                account.active as i64,
                account.credit_limit,
                account.closing_day,
                account.due_day,
                account.loan_monthly_rate,
                account.loan_min_payment,
                account_id,
            ],
        )?;
        self.get_account(account_id)
    }

    /// Exclui somente conta sem movimentação (como no app atual).
    pub fn delete_account(&self, account_id: i64) -> DbResult<()> {
        self.get_account(account_id)?;
        let used: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM transactions WHERE account_id = ?1 OR transfer_account_id = ?1",
            params![account_id],
            |row| row.get(0),
        )?;
        if used > 0 {
            return Err(DbError::Business(
                "conta possui transações; desative em vez de excluir".to_string(),
            ));
        }
        self.conn
            .execute("DELETE FROM accounts WHERE id = ?1", params![account_id])?;
        Ok(())
    }

    pub fn list_accounts(&self, profile_id: Option<i64>) -> DbResult<Vec<AccountRow>> {
        let mut stmt = match profile_id {
            Some(_pid) => self.conn.prepare(
                "SELECT id, profile_id, name, type, initial_balance, active, credit_limit, closing_day, due_day, loan_rate, loan_min_payment
                 FROM accounts WHERE profile_id = ?1 ORDER BY id",
            )?,
            None => self.conn.prepare(
                "SELECT id, profile_id, name, type, initial_balance, active, credit_limit, closing_day, due_day, loan_rate, loan_min_payment
                 FROM accounts ORDER BY id",
            )?,
        };
        let rows = match profile_id {
            Some(pid) => stmt.query_map(params![pid], map_account)?,
            None => stmt.query_map([], map_account)?,
        };
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    /// Saldo até `as_of` (padrão: hoje) e efeito das transações futuras.
    pub fn account_balances(&self, account_id: i64, as_of: Option<IsoDate>) -> DbResult<Balances> {
        let account = self.get_account(account_id)?;
        let cutoff = as_of
            .unwrap_or_else(|| {
                chrono::Local::now()
                    .format("%Y-%m-%d")
                    .to_string()
                    .parse()
                    .unwrap_or(IsoDate {
                        year: 2026,
                        month: 1,
                        day: 1,
                    })
            })
            .to_string();
        let inflow: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(amount), 0) FROM transactions WHERE account_id = ?1 AND date <= ?2",
            params![account_id, cutoff],
            |row| row.get(0),
        )?;
        let transfers_in: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE transfer_account_id = ?1 AND date <= ?2",
            params![account_id, cutoff],
            |row| row.get(0),
        )?;
        let future_out: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(amount), 0) FROM transactions WHERE account_id = ?1 AND date > ?2",
            params![account_id, cutoff],
            |row| row.get(0),
        )?;
        let future_transfers: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE transfer_account_id = ?1 AND date > ?2",
            params![account_id, cutoff],
            |row| row.get(0),
        )?;
        Ok(Balances {
            balance: account.initial_balance + inflow + transfers_in,
            future: future_out + future_transfers,
        })
    }

    // ---------- categorias ----------

    pub fn create_category(
        &self,
        profile_id: Option<i64>,
        category: &Category,
    ) -> DbResult<CategoryRow> {
        category.validate()?;
        if let Some(parent) = category.parent_id {
            self.get_category(parent)?;
        }
        self.conn.execute(
            "INSERT INTO categories (profile_id, name, kind, parent_id) VALUES (?1, ?2, ?3, ?4)",
            params![
                profile_id,
                norm(&category.name),
                category.kind.as_str(),
                category.parent_id
            ],
        )?;
        self.get_category(self.conn.last_insert_rowid())
    }

    pub fn update_category(&self, category_id: i64, category: &Category) -> DbResult<CategoryRow> {
        self.get_category(category_id)?;
        category.validate()?;
        if let Some(parent) = category.parent_id {
            if parent == category_id {
                return Err(DbError::Business(
                    "categoria pai não pode ser ela mesma".to_string(),
                ));
            }
            self.get_category(parent)?;
        }
        self.conn.execute(
            "UPDATE categories SET name = ?1, kind = ?2, parent_id = ?3 WHERE id = ?4",
            params![
                norm(&category.name),
                category.kind.as_str(),
                category.parent_id,
                category_id
            ],
        )?;
        self.get_category(category_id)
    }

    /// Exclui categoria sem filhos e sem uso em transações/splits/títulos.
    pub fn delete_category(&self, category_id: i64) -> DbResult<()> {
        self.get_category(category_id)?;
        let children: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM categories WHERE parent_id = ?1",
            params![category_id],
            |row| row.get(0),
        )?;
        let used: i64 = self.conn.query_row(
            "SELECT (SELECT COUNT(*) FROM transactions WHERE category_id = ?1)
             + (SELECT COUNT(*) FROM splits WHERE category_id = ?1)
             + (SELECT COUNT(*) FROM titles WHERE category_id = ?1)",
            params![category_id],
            |row| row.get(0),
        )?;
        if children > 0 || used > 0 {
            return Err(DbError::Business(
                "categoria em uso ou com subcategorias; não pode ser excluída".to_string(),
            ));
        }
        self.conn
            .execute("DELETE FROM categories WHERE id = ?1", params![category_id])?;
        Ok(())
    }

    pub fn get_category(&self, category_id: i64) -> DbResult<CategoryRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, name, kind, parent_id FROM categories WHERE id = ?1",
                params![category_id],
                map_category,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("categoria {category_id} não encontrada")))
    }

    pub fn list_categories(
        &self,
        profile_id: Option<i64>,
        kind: Option<CategoryKind>,
    ) -> DbResult<Vec<CategoryRow>> {
        let (sql, bind_id, bind_kind): (&str, Option<i64>, Option<&str>) = match (profile_id, kind) {
            (Some(pid), Some(k)) => (
                "SELECT id, profile_id, name, kind, parent_id FROM categories WHERE profile_id = ?1 AND kind = ?2 ORDER BY name",
                Some(pid),
                Some(k.as_str()),
            ),
            (Some(pid), None) => (
                "SELECT id, profile_id, name, kind, parent_id FROM categories WHERE profile_id = ?1 ORDER BY name",
                Some(pid),
                None,
            ),
            (None, Some(k)) => (
                "SELECT id, profile_id, name, kind, parent_id FROM categories WHERE kind = ?1 ORDER BY name",
                None,
                Some(k.as_str()),
            ),
            (None, None) => (
                "SELECT id, profile_id, name, kind, parent_id FROM categories ORDER BY name",
                None,
                None,
            ),
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = match (bind_id, bind_kind) {
            (Some(pid), Some(k)) => stmt.query_map(params![pid, k], map_category)?,
            (Some(pid), None) => stmt.query_map(params![pid], map_category)?,
            (None, Some(k)) => stmt.query_map(params![k], map_category)?,
            (None, None) => stmt.query_map([], map_category)?,
        };
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    // ---------- transações ----------

    pub fn create_transaction(
        &mut self,
        profile_id: Option<i64>,
        txn: &Transaction,
    ) -> DbResult<TransactionRow> {
        txn.validate()?;
        self.get_account(txn.account_id)?;
        if let Some(cat) = txn.category_id {
            self.get_category(cat)?;
        }
        for split in &txn.splits {
            self.get_category(split.category_id)?;
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO transactions (profile_id, date, description, account_id, amount, category_id, transfer_account_id, cost_center_id, notes, reconciled, doc_issued, title_id, external_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                profile_id,
                txn.date.to_string(),
                norm(&txn.description),
                txn.account_id,
                txn.amount,
                txn.category_id,
                txn.transfer_account_id,
                txn.cost_center_id,
                norm(&txn.notes),
                txn.reconciled as i64,
                txn.doc_issued as i64,
                txn.title_id,
                txn.external_id,
                now_stamp(),
            ],
        )?;
        let id = tx.last_insert_rowid();
        for split in &txn.splits {
            tx.execute(
                "INSERT INTO splits (transaction_id, category_id, amount, cost_center_id) VALUES (?1, ?2, ?3, ?4)",
                params![id, split.category_id, split.amount, split.cost_center_id],
            )?;
        }
        tx.commit()?;
        self.get_transaction(id)
    }

    pub fn get_transaction(&self, transaction_id: i64) -> DbResult<TransactionRow> {
        let mut row = self
            .conn
            .query_row(
                "SELECT id, profile_id, date, description, account_id, amount, category_id, transfer_account_id, cost_center_id, notes, reconciled, doc_issued, title_id, external_id, updated_at
                 FROM transactions WHERE id = ?1",
                params![transaction_id],
                |row| map_transaction(row, &[]),
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("transação {transaction_id} não encontrada")))?;
        row.splits = self.list_splits(transaction_id)?;
        Ok(row)
    }

    fn list_splits(&self, transaction_id: i64) -> DbResult<Vec<Split>> {
        let mut stmt = self.conn.prepare(
            "SELECT category_id, amount, cost_center_id FROM splits WHERE transaction_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![transaction_id], |row| {
            Ok(Split {
                category_id: row.get(0)?,
                amount: row.get(1)?,
                cost_center_id: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    pub fn list_transactions(
        &self,
        profile_id: Option<i64>,
        account_id: Option<i64>,
        start: Option<&str>,
        end: Option<&str>,
    ) -> DbResult<Vec<TransactionRow>> {
        let mut sql = String::from(
            "SELECT id, profile_id, date, description, account_id, amount, category_id, transfer_account_id, cost_center_id, notes, reconciled, doc_issued, title_id, external_id, updated_at
             FROM transactions WHERE 1 = 1",
        );
        let mut binds: Vec<String> = Vec::new();
        let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(pid) = profile_id {
            binds.push(format!(" AND profile_id = ?{}", params_vec.len() + 1));
            params_vec.push(pid.into());
        }
        if let Some(acc) = account_id {
            binds.push(format!(" AND account_id = ?{}", params_vec.len() + 1));
            params_vec.push(acc.into());
        }
        if let Some(s) = start {
            binds.push(format!(" AND date >= ?{}", params_vec.len() + 1));
            params_vec.push(s.to_string().into());
        }
        if let Some(e) = end {
            binds.push(format!(" AND date <= ?{}", params_vec.len() + 1));
            params_vec.push(e.to_string().into());
        }
        sql.push_str(&binds.concat());
        sql.push_str(" ORDER BY date, id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params_vec.iter()), |row| {
            map_transaction(row, &[])
        })?;
        let mut result: Vec<TransactionRow> = Vec::new();
        for row in rows {
            let mut row = row?;
            row.splits = self.list_splits(row.id)?;
            result.push(row);
        }
        Ok(result)
    }

    fn assert_not_locked(&self, transaction: &TransactionRow) -> DbResult<()> {
        // Busca a sessão pelo id gravado na leitura crua.
        let session_status: Option<String> = self
            .conn
            .query_row(
                "SELECT status FROM reconcile_sessions WHERE id = (
                    SELECT reconcile_session_id FROM transactions WHERE id = ?1)",
                params![transaction.id],
                |row| row.get(0),
            )
            .optional()?;
        if session_status.as_deref() == Some("closed") {
            return Err(DbError::Business(
                "transação de conciliação fechada; reabra a sessão para alterar".to_string(),
            ));
        }
        Ok(())
    }

    /// Edita uma transação (e seus splits) numa única transação SQLite.
    pub fn update_transaction(
        &mut self,
        transaction_id: i64,
        txn: &Transaction,
    ) -> DbResult<TransactionRow> {
        let existing = self.get_transaction(transaction_id)?;
        self.assert_not_locked(&existing)?;
        txn.validate()?;
        self.get_account(txn.account_id)?;
        if let Some(cat) = txn.category_id {
            self.get_category(cat)?;
        }
        for split in &txn.splits {
            self.get_category(split.category_id)?;
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE transactions SET date = ?1, description = ?2, account_id = ?3, amount = ?4,
             category_id = ?5, transfer_account_id = ?6, cost_center_id = ?7, notes = ?8,
             doc_issued = ?9, external_id = ?10, updated_at = ?11 WHERE id = ?12",
            params![
                txn.date.to_string(),
                norm(&txn.description),
                txn.account_id,
                txn.amount,
                txn.category_id,
                txn.transfer_account_id,
                txn.cost_center_id,
                norm(&txn.notes),
                txn.doc_issued as i64,
                if txn.external_id.is_empty() {
                    existing.external_id.clone()
                } else {
                    txn.external_id.clone()
                },
                now_stamp(),
                transaction_id,
            ],
        )?;
        tx.execute(
            "DELETE FROM splits WHERE transaction_id = ?1",
            params![transaction_id],
        )?;
        for split in &txn.splits {
            tx.execute(
                "INSERT INTO splits (transaction_id, category_id, amount, cost_center_id) VALUES (?1, ?2, ?3, ?4)",
                params![transaction_id, split.category_id, split.amount, split.cost_center_id],
            )?;
        }
        tx.commit()?;
        self.get_transaction(transaction_id)
    }

    // ---------- conciliação ----------

    fn signed_sum_for_account(
        &self,
        account_id: i64,
        reconciled: bool,
        up_to: Option<&str>,
    ) -> DbResult<(i64, i64)> {
        // (total assinado, contagem) dos lançamentos da conta no estado dado.
        let (sql, cutoff): (&str, String) = match up_to {
            Some(date) => (
                "SELECT COALESCE(SUM(CASE WHEN account_id = ?1 THEN amount ELSE -amount END), 0), COUNT(*)
                 FROM transactions
                 WHERE (account_id = ?1 OR transfer_account_id = ?1)
                   AND reconciled = ?2 AND date <= ?3",
                date.to_string(),
            ),
            None => (
                "SELECT COALESCE(SUM(CASE WHEN account_id = ?1 THEN amount ELSE -amount END), 0), COUNT(*)
                 FROM transactions
                 WHERE (account_id = ?1 OR transfer_account_id = ?1) AND reconciled = ?2",
                String::new(),
            ),
        };
        let row = if up_to.is_some() {
            self.conn
                .query_row(sql, params![account_id, reconciled as i64, cutoff], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })?
        } else {
            self.conn
                .query_row(sql, params![account_id, reconciled as i64], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })?
        };
        Ok(row)
    }

    pub fn reconciliation_summary(&self, account_id: i64) -> DbResult<ReconciliationSummary> {
        let balance = self.account_balances(account_id, None)?.balance;
        let (reconciled_total, _) = self.signed_sum_for_account(account_id, true, None)?;
        let (pending_total, pending_count) =
            self.signed_sum_for_account(account_id, false, None)?;
        Ok(ReconciliationSummary {
            account_id,
            balance,
            reconciled_total,
            pending_count,
            pending_total,
            difference: balance - reconciled_total,
        })
    }

    pub fn create_reconcile_session(
        &self,
        profile_id: Option<i64>,
        account_id: i64,
        statement_date: IsoDate,
        statement_balance: i64,
    ) -> DbResult<SessionSummary> {
        self.get_account(account_id)?;
        self.conn.execute(
            "INSERT INTO reconcile_sessions (profile_id, account_id, statement_date, statement_balance, status, created_at, closed_at)
             VALUES (?1, ?2, ?3, ?4, 'open', ?5, '')",
            params![profile_id, account_id, statement_date.to_string(), statement_balance, now_stamp()],
        )?;
        let id = self.conn.last_insert_rowid();
        self.session_summary(id)
    }

    pub fn get_reconcile_session(&self, session_id: i64) -> DbResult<ReconcileSessionRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, account_id, statement_date, statement_balance, status, created_at, closed_at
                 FROM reconcile_sessions WHERE id = ?1",
                params![session_id],
                |row| {
                    Ok(ReconcileSessionRow {
                        id: row.get(0)?,
                        profile_id: row.get(1)?,
                        account_id: row.get(2)?,
                        statement_date: row.get(3)?,
                        statement_balance: row.get(4)?,
                        status: row.get(5)?,
                        created_at: row.get(6)?,
                        closed_at: row.get(7)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("sessão de conciliação {session_id} não encontrada")))
    }

    pub fn session_summary(&self, session_id: i64) -> DbResult<SessionSummary> {
        let session = self.get_reconcile_session(session_id)?;
        let (reconciled_total, _) =
            self.signed_sum_for_account(session.account_id, true, Some(&session.statement_date))?;
        let (pending_total, pending_count) =
            self.signed_sum_for_account(session.account_id, false, Some(&session.statement_date))?;
        Ok(SessionSummary {
            difference: session.statement_balance - reconciled_total,
            reconciled_total_up_to: reconciled_total,
            pending_count_up_to: pending_count,
            pending_total_up_to: pending_total,
            id: session.id,
            account_id: session.account_id,
            statement_date: session.statement_date,
            statement_balance: session.statement_balance,
            status: session.status,
            created_at: session.created_at,
            closed_at: session.closed_at,
        })
    }

    pub fn list_reconcile_sessions(
        &self,
        profile_id: Option<i64>,
        account_id: Option<i64>,
    ) -> DbResult<Vec<SessionSummary>> {
        let ids: Vec<i64> = {
            let mut stmt = match (profile_id, account_id) {
                (Some(_pid), Some(_acc)) => self.conn.prepare(
                    "SELECT id FROM reconcile_sessions WHERE profile_id = ?1 AND account_id = ?2 ORDER BY id",
                )?,
                (Some(_pid), None) => self.conn.prepare(
                    "SELECT id FROM reconcile_sessions WHERE profile_id = ?1 ORDER BY id",
                )?,
                (None, Some(_acc)) => self.conn.prepare(
                    "SELECT id FROM reconcile_sessions WHERE account_id = ?1 ORDER BY id",
                )?,
                (None, None) => self.conn.prepare("SELECT id FROM reconcile_sessions ORDER BY id")?,
            };
            match (profile_id, account_id) {
                (Some(pid), Some(acc)) => stmt
                    .query_map(params![pid, acc], |row| row.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?,
                (Some(pid), None) => stmt
                    .query_map(params![pid], |row| row.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?,
                (None, Some(acc)) => stmt
                    .query_map(params![acc], |row| row.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?,
                (None, None) => stmt
                    .query_map([], |row| row.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?,
            }
        };
        ids.iter().map(|id| self.session_summary(*id)).collect()
    }

    pub fn set_reconciled(
        &mut self,
        transaction_id: i64,
        reconciled: bool,
        session_id: Option<i64>,
    ) -> DbResult<()> {
        let txn = self.get_transaction(transaction_id)?;
        self.assert_not_locked(&txn)?;
        if reconciled {
            self.conn.execute(
                "UPDATE transactions SET reconciled = 1, reconciled_at = ?1, reconcile_session_id = ?2, updated_at = ?3 WHERE id = ?4",
                params![now_stamp(), session_id, now_stamp(), transaction_id],
            )?;
        } else {
            self.conn.execute(
                "UPDATE transactions SET reconciled = 0, reconciled_at = '', reconcile_session_id = NULL, updated_at = ?1 WHERE id = ?2",
                params![now_stamp(), transaction_id],
            )?;
        }
        Ok(())
    }

    /// Concilia lançamentos até a data do extrato (todos, ou só os ids dados).
    pub fn reconcile_up_to(
        &mut self,
        session_id: i64,
        transaction_ids: Option<&[i64]>,
    ) -> DbResult<SessionSummary> {
        let session = self.get_reconcile_session(session_id)?;
        if session.status != "open" {
            return Err(DbError::Business(
                "conciliação encerrada não aceita lançamentos".into(),
            ));
        }
        let candidates: Vec<i64> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM transactions
                 WHERE (account_id = ?1 OR transfer_account_id = ?1)
                   AND date <= ?2 AND reconciled = 0 ORDER BY date, id",
            )?;
            let rows = stmt
                .query_map(params![session.account_id, session.statement_date], |row| {
                    row.get::<_, i64>(0)
                })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let targets: Vec<i64> = match transaction_ids {
            None => candidates,
            Some(wanted) => {
                let missing = wanted.iter().any(|id| !candidates.contains(id));
                if missing {
                    return Err(DbError::Business(
                        "alguns lançamentos não estão pendentes até a data do extrato desta conta"
                            .into(),
                    ));
                }
                wanted.to_vec()
            }
        };
        for id in targets {
            self.set_reconciled(id, true, Some(session_id))?;
        }
        self.session_summary(session_id)
    }

    pub fn close_reconcile_session(&mut self, session_id: i64) -> DbResult<SessionSummary> {
        let session = self.get_reconcile_session(session_id)?;
        if session.status != "open" {
            return Err(DbError::Business("conciliação já está encerrada".into()));
        }
        let summary = self.session_summary(session_id)?;
        if summary.pending_count_up_to > 0 {
            return Err(DbError::Business(format!(
                "restam {} lançamento(s) até {} sem conciliar",
                summary.pending_count_up_to, session.statement_date
            )));
        }
        self.conn.execute(
            "UPDATE reconcile_sessions SET status = 'closed', closed_at = ?1 WHERE id = ?2",
            params![now_stamp(), session_id],
        )?;
        self.session_summary(session_id)
    }

    pub fn reopen_reconcile_session(&mut self, session_id: i64) -> DbResult<SessionSummary> {
        let session = self.get_reconcile_session(session_id)?;
        if session.status != "closed" {
            return Err(DbError::Business("conciliação já está aberta".into()));
        }
        self.conn.execute(
            "UPDATE reconcile_sessions SET status = 'open', closed_at = '' WHERE id = ?1",
            params![session_id],
        )?;
        self.session_summary(session_id)
    }

    pub fn delete_transaction(&mut self, transaction_id: i64) -> DbResult<()> {
        let txn = self.get_transaction(transaction_id)?;
        self.assert_not_locked(&txn)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM splits WHERE transaction_id = ?1",
            params![transaction_id],
        )?;
        tx.execute(
            "DELETE FROM transactions WHERE id = ?1",
            params![transaction_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Verdadeiro se já existe lançamento igual na conta (chave do importador).
    pub fn transaction_exists(
        &self,
        account_id: i64,
        date: &str,
        amount: i64,
        description: &str,
    ) -> DbResult<bool> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM transactions
                 WHERE account_id = ?1 AND date = ?2 AND amount = ?3 AND UPPER(description) = ?4
                 LIMIT 1",
                params![account_id, date, amount, norm(description)],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Categoria mais usada para esta descrição no perfil (sugestão do importador).
    pub fn suggest_category_id(
        &self,
        profile_id: Option<i64>,
        description: &str,
    ) -> DbResult<Option<i64>> {
        let found: Option<i64> = match profile_id {
            Some(pid) => self
                .conn
                .query_row(
                    "SELECT category_id FROM transactions
                     WHERE profile_id = ?1 AND UPPER(description) = ?2 AND category_id IS NOT NULL
                     GROUP BY category_id ORDER BY COUNT(*) DESC LIMIT 1",
                    params![pid, norm(description)],
                    |row| row.get(0),
                )
                .optional()?,
            None => self
                .conn
                .query_row(
                    "SELECT category_id FROM transactions
                     WHERE UPPER(description) = ?1 AND category_id IS NOT NULL
                     GROUP BY category_id ORDER BY COUNT(*) DESC LIMIT 1",
                    params![norm(description)],
                    |row| row.get(0),
                )
                .optional()?,
        };
        Ok(found)
    }

    /// Importa lançamentos deduplicando por `external_id` (OFX) e, quando
    /// ausente, pela chave (conta, data, valor, descrição). Persiste o
    /// `external_id` — reimportar o mesmo arquivo não duplica.
    pub fn import_transactions(
        &mut self,
        profile_id: Option<i64>,
        account_id: i64,
        items: &[ImportCommitItem],
    ) -> DbResult<ImportCommitResult> {
        self.get_account(account_id)?;
        let mut imported = 0usize;
        let mut skipped = 0usize;
        for item in items {
            if item.amount == 0 {
                return Err(DbError::Business(
                    "transação importada com valor zero".to_string(),
                ));
            }
            if !item.external_id.is_empty()
                && self
                    .get_transaction_by_external_id(account_id, &item.external_id)?
                    .is_some()
            {
                skipped += 1;
                continue;
            }
            if self.transaction_exists(
                account_id,
                &item.date.to_string(),
                item.amount,
                &item.description,
            )? {
                skipped += 1;
                continue;
            }
            let category_id = match item.category_id {
                Some(cat) => Some(cat),
                None => self.suggest_category_id(profile_id, &item.description)?,
            };
            self.create_transaction(
                profile_id,
                &Transaction {
                    id: None,
                    date: item.date,
                    account_id,
                    amount: item.amount,
                    description: item.description.clone(),
                    category_id,
                    transfer_account_id: None,
                    cost_center_id: None,
                    splits: vec![],
                    notes: String::new(),
                    reconciled: false,
                    reconcile_session_id: None,
                    doc_issued: false,
                    title_id: None,
                    external_id: item.external_id.clone(),
                    updated_at: String::new(),
                },
            )?;
            imported += 1;
        }
        Ok(ImportCommitResult { imported, skipped })
    }

    /// Título já lançado a partir de uma chave de acesso de NF-e (dedup).
    pub fn title_by_nfe_key(
        &self,
        profile_id: Option<i64>,
        key: &str,
    ) -> DbResult<Option<TitleRow>> {
        if key.trim().is_empty() {
            return Ok(None);
        }
        let found = self
            .conn
            .query_row(
                "SELECT id FROM titles WHERE nfe_key = ?2 AND (?1 IS NULL OR profile_id = ?1) LIMIT 1",
                params![profile_id, key.trim()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        match found {
            Some(id) => Ok(Some(self.get_title(id)?)),
            None => Ok(None),
        }
    }

    /// Importa uma NF-e de fornecedor já parseada: garante o favorecido
    /// (por documento), cadastra/atualiza itens no catálogo com entrada de
    /// estoque (opcional) e lança títulos a pagar pelas duplicatas — ou um
    /// título único pelo total. Reimportar a mesma chave é recusado.
    pub fn import_nfe(
        &mut self,
        profile_id: Option<i64>,
        nfe: &NfeData,
        account_id: Option<i64>,
        category_id: Option<i64>,
        import_items: bool,
    ) -> DbResult<NfeImportResult> {
        if nfe.access_key.trim().is_empty() {
            return Err(DbError::Business("NF-e sem chave de acesso".to_string()));
        }
        if self
            .title_by_nfe_key(profile_id, &nfe.access_key)?
            .is_some()
        {
            return Err(DbError::Business(format!(
                "NF-e {} já importada (chave de acesso duplicada)",
                nfe.number
            )));
        }
        if let Some(pid) = profile_id {
            let profile = self.get_profile(pid)?;
            let profile_doc = digits_only(&profile.cnpj);
            let dest_doc = digits_only(&nfe.recipient_document);
            if !profile_doc.is_empty() && !dest_doc.is_empty() && profile_doc != dest_doc {
                return Err(DbError::Business(
                    "destinatário da NF-e difere do CNPJ/CPF do perfil ativo".to_string(),
                ));
            }
        }
        if let Some(acc) = account_id {
            self.get_account(acc)?;
        }
        if let Some(cat) = category_id {
            self.get_category(cat)?;
        }
        let emit_doc = digits_only(&nfe.emitter_document);
        let existing = self
            .list_favorecidos(profile_id, false)?
            .into_iter()
            .find(|f| !emit_doc.is_empty() && digits_only(&f.document) == emit_doc);
        let (favorecido_id, favorecido_created, payment_terms_days) = match existing {
            Some(fav) => {
                if fav.kind == "customer" {
                    self.update_favorecido(
                        fav.id,
                        &Favorecido {
                            id: Some(fav.id),
                            name: fav.name.clone(),
                            kind: "both".to_string(),
                            document: fav.document.clone(),
                            phone: fav.phone.clone(),
                            email: fav.email.clone(),
                            notes: fav.notes.clone(),
                            active: fav.active,
                            payment_terms_days: fav.payment_terms_days,
                            credit_limit: fav.credit_limit,
                        },
                    )?;
                }
                (fav.id, false, fav.payment_terms_days)
            }
            None => {
                let notes = [
                    if nfe.emitter_ie.trim().is_empty() {
                        String::new()
                    } else {
                        format!("IE {}", nfe.emitter_ie.trim())
                    },
                    nfe.emitter_address.clone(),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
                let created = self.create_favorecido(
                    profile_id,
                    &Favorecido {
                        id: None,
                        name: nfe.emitter_name.clone(),
                        kind: "supplier".to_string(),
                        document: nfe.emitter_document.clone(),
                        phone: String::new(),
                        email: String::new(),
                        notes,
                        active: true,
                        payment_terms_days: 0,
                        credit_limit: 0,
                    },
                )?;
                (created.id, true, 0)
            }
        };

        let (mut items_created, mut items_updated) = (0usize, 0usize);
        if import_items {
            for item in &nfe.items {
                let catalog = self.list_catalog_items(profile_id, false)?;
                let found = catalog.iter().find(|row| {
                    (!item.code.is_empty() && norm(&row.sku) == norm(&item.code))
                        || (!item.gtin.is_empty() && row.gtin == item.gtin)
                        || norm(&row.name) == norm(&item.description)
                });
                match found {
                    Some(row) => {
                        self.update_catalog_item(row.id, &catalog_item_merged(row, item))?;
                        items_updated += 1;
                    }
                    None => {
                        self.create_catalog_item(profile_id, &catalog_item_from_nfe(item))?;
                        items_created += 1;
                    }
                }
            }
        }

        let emit_iso = IsoDate::parse(&nfe.emit_date).map_err(DbError::from)?;
        let mut title_specs: Vec<(String, i64, IsoDate)> = Vec::new();
        if nfe.duplicates.iter().any(|d| d.amount > 0) {
            for dup in &nfe.duplicates {
                if dup.amount <= 0 {
                    continue;
                }
                let due = IsoDate::parse(&dup.due_date).map_err(DbError::from)?;
                let label = if dup.number.trim().is_empty() {
                    format!("NF-E {}", nfe.number)
                } else {
                    format!("NF-E {} · PARC {}", nfe.number, dup.number.trim())
                };
                title_specs.push((label, dup.amount, due));
            }
        }
        if title_specs.is_empty() {
            if nfe.total <= 0 {
                return Err(DbError::Business(
                    "NF-e sem valor total para lançar o título".to_string(),
                ));
            }
            let due = if payment_terms_days > 0 {
                emit_iso.add_days(payment_terms_days)
            } else {
                emit_iso
            };
            title_specs.push((format!("NF-E {}", nfe.number), nfe.total, due));
        }
        let notes = format!(
            "Chave {} · Série {} · Emissão {}",
            nfe.access_key, nfe.series, nfe.emit_date
        );
        let mut titles_created = 0usize;
        let mut total_cents: i64 = 0;
        for (description, amount, due_date) in &title_specs {
            let created = self.create_title(
                profile_id,
                &Title {
                    id: None,
                    title_type: TitleType::Payable,
                    description: description.clone(),
                    amount: *amount,
                    due_date: *due_date,
                    status: TitleStatus::Open,
                    account_id,
                    category_id,
                    cost_center_id: None,
                    notes: notes.clone(),
                    paid_date: String::new(),
                    paid_amount: 0,
                    favorecido: nfe.emitter_name.clone(),
                    favorecido_id: Some(favorecido_id),
                    invoice_id: None,
                    card_invoice_id: None,
                    installment_no: 1,
                    installment_total: 1,
                    recurrence_id: String::new(),
                    recurrence_kind: String::new(),
                    recurrence_interval: String::new(),
                    updated_at: String::new(),
                },
            )?;
            self.conn.execute(
                "UPDATE titles SET nfe_key = ?1 WHERE id = ?2",
                params![nfe.access_key, created.id],
            )?;
            titles_created += 1;
            total_cents += amount;
        }
        Ok(NfeImportResult {
            favorecido_id,
            favorecido_created,
            items_created,
            items_updated,
            titles_created,
            total_cents,
        })
    }

    pub fn get_transaction_by_external_id(
        &self,
        account_id: i64,
        external_id: &str,
    ) -> DbResult<Option<TransactionRow>> {
        if external_id.is_empty() {
            return Ok(None);
        }
        let found = self
            .conn
            .query_row(
                "SELECT id FROM transactions WHERE account_id = ?1 AND external_id = ?2 LIMIT 1",
                params![account_id, external_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        match found {
            Some(id) => Ok(Some(self.get_transaction(id)?)),
            None => Ok(None),
        }
    }

    // ---------- títulos ----------

    pub fn create_title(&mut self, profile_id: Option<i64>, title: &Title) -> DbResult<TitleRow> {
        title.validate()?;
        if let Some(acc) = title.account_id {
            self.get_account(acc)?;
        }
        if let Some(cat) = title.category_id {
            self.get_category(cat)?;
        }
        self.conn.execute(
            "INSERT INTO titles (profile_id, type, description, amount, due_date, status, account_id, category_id, cost_center_id, notes, paid_date, paid_amount, favorecido, favorecido_id, invoice_id, updated_at, card_invoice_id, installment_no, installment_total, recurrence_id, recurrence_kind, recurrence_interval)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
            params![
                profile_id,
                title.title_type.as_str(),
                norm(&title.description),
                title.amount,
                title.due_date.to_string(),
                title.status.as_str(),
                title.account_id,
                title.category_id,
                title.cost_center_id,
                norm(&title.notes),
                title.paid_date,
                title.paid_amount,
                norm(&title.favorecido),
                title.favorecido_id,
                title.invoice_id,
                now_stamp(),
                title.card_invoice_id,
                if title.installment_no > 0 { title.installment_no } else { 1 },
                if title.installment_total > 0 { title.installment_total } else { 1 },
                norm(&title.recurrence_id),
                norm(&title.recurrence_kind),
                norm(&title.recurrence_interval),
            ],
        )?;
        self.get_title(self.conn.last_insert_rowid())
    }

    pub fn update_title(&mut self, title_id: i64, title: &Title) -> DbResult<TitleRow> {
        let existing = self.get_title(title_id)?;
        if existing.paid_amount > title.amount {
            return Err(DbError::Business(
                "o novo valor é menor que o já pago do título".to_string(),
            ));
        }
        title.validate()?;
        if let Some(acc) = title.account_id {
            self.get_account(acc)?;
        }
        if let Some(cat) = title.category_id {
            self.get_category(cat)?;
        }
        self.conn.execute(
            "UPDATE titles SET type = ?1, description = ?2, amount = ?3, due_date = ?4,
             status = ?5, account_id = ?6, category_id = ?7, cost_center_id = ?8,
             notes = ?9, paid_date = ?10, paid_amount = ?11, favorecido = ?12, favorecido_id = ?13, invoice_id = ?14, updated_at = ?15,
             card_invoice_id = ?16, installment_no = ?17, installment_total = ?18, recurrence_id = ?19, recurrence_kind = ?20, recurrence_interval = ?21 WHERE id = ?22",
            params![
                title.title_type.as_str(),
                norm(&title.description),
                title.amount,
                title.due_date.to_string(),
                title.status.as_str(),
                title.account_id,
                title.category_id,
                title.cost_center_id,
                norm(&title.notes),
                title.paid_date,
                title.paid_amount,
                norm(&title.favorecido),
                title.favorecido_id,
                title.invoice_id,
                now_stamp(),
                title.card_invoice_id,
                if title.installment_no > 0 { title.installment_no } else { 1 },
                if title.installment_total > 0 { title.installment_total } else { 1 },
                norm(&title.recurrence_id),
                norm(&title.recurrence_kind),
                norm(&title.recurrence_interval),
                title_id,
            ],
        )?;
        self.get_title(title_id)
    }

    /// Exclui somente título sem baixa (como no app atual, desvincula antes).
    pub fn delete_title(&mut self, title_id: i64) -> DbResult<()> {
        let title = self.get_title(title_id)?;
        if title.paid_amount > 0 {
            return Err(DbError::Business(
                "título com baixa não pode ser excluído".to_string(),
            ));
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE transactions SET title_id = NULL WHERE title_id = ?1",
            params![title_id],
        )?;
        tx.execute("DELETE FROM titles WHERE id = ?1", params![title_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_title(&self, title_id: i64) -> DbResult<TitleRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, type, description, amount, due_date, status, account_id, category_id, cost_center_id, notes, paid_date, paid_amount, favorecido, favorecido_id, invoice_id, updated_at, nfe_key, card_invoice_id, installment_no, installment_total, recurrence_id, recurrence_kind, recurrence_interval
                 FROM titles WHERE id = ?1",
                params![title_id],
                map_title,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("título {title_id} não encontrado")))
    }

    pub fn list_titles(
        &self,
        profile_id: Option<i64>,
        status: Option<TitleStatus>,
    ) -> DbResult<Vec<TitleRow>> {
        let mut stmt = match (profile_id, status) {
            (Some(_pid), Some(_st)) => self.conn.prepare(
                "SELECT id, profile_id, type, description, amount, due_date, status, account_id, category_id, cost_center_id, notes, paid_date, paid_amount, favorecido, favorecido_id, invoice_id, updated_at, nfe_key, card_invoice_id, installment_no, installment_total, recurrence_id, recurrence_kind, recurrence_interval
                 FROM titles WHERE profile_id = ?1 AND status = ?2 ORDER BY due_date, id",
            )?,
            (Some(_pid), None) => self.conn.prepare(
                "SELECT id, profile_id, type, description, amount, due_date, status, account_id, category_id, cost_center_id, notes, paid_date, paid_amount, favorecido, favorecido_id, invoice_id, updated_at, nfe_key, card_invoice_id, installment_no, installment_total, recurrence_id, recurrence_kind, recurrence_interval
                 FROM titles WHERE profile_id = ?1 ORDER BY due_date, id",
            )?,
            (None, Some(_st)) => self.conn.prepare(
                "SELECT id, profile_id, type, description, amount, due_date, status, account_id, category_id, cost_center_id, notes, paid_date, paid_amount, favorecido, favorecido_id, invoice_id, updated_at, nfe_key, card_invoice_id, installment_no, installment_total, recurrence_id, recurrence_kind, recurrence_interval
                 FROM titles WHERE status = ?1 ORDER BY due_date, id",
            )?,
            (None, None) => self.conn.prepare(
                "SELECT id, profile_id, type, description, amount, due_date, status, account_id, category_id, cost_center_id, notes, paid_date, paid_amount, favorecido, favorecido_id, invoice_id, updated_at, nfe_key, card_invoice_id, installment_no, installment_total, recurrence_id, recurrence_kind, recurrence_interval
                 FROM titles ORDER BY due_date, id",
            )?,
        };
        let rows = match (profile_id, status) {
            (Some(pid), Some(st)) => stmt.query_map(params![pid, st.as_str()], map_title)?,
            (Some(pid), None) => stmt.query_map(params![pid], map_title)?,
            (None, Some(st)) => stmt.query_map(params![st.as_str()], map_title)?,
            (None, None) => stmt.query_map([], map_title)?,
        };
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    /// Baixa de título por transação (mesma regra do `settle_title` Python):
    /// valida sentido/conta/saldo, vincula a transação e marca conciliada.
    pub fn settle_title(
        &mut self,
        title_id: i64,
        transaction_id: i64,
    ) -> DbResult<(TitleRow, TransactionRow)> {
        let title = self.get_title(title_id)?;
        let txn = self.get_transaction(transaction_id)?;
        self.assert_not_locked(&txn)?;
        let status = TitleStatus::parse(&title.status)?;
        if !status.is_open_like() {
            return Err(DbError::Business("o título não está em aberto".to_string()));
        }
        if let Some(linked) = txn.title_id {
            if linked == title_id {
                return Ok((title, txn));
            }
            return Err(DbError::Business(
                "a transação já está vinculada a outro título".to_string(),
            ));
        }
        if let Some(acc) = title.account_id {
            if acc != txn.account_id {
                return Err(DbError::Business(
                    "a conta da transação difere da conta do título".to_string(),
                ));
            }
        }
        let title_type = TitleType::parse(&title.title_type)?;
        let amount = match title_type {
            TitleType::Payable => {
                if txn.amount >= 0 {
                    return Err(DbError::Business(
                        "um título a pagar exige uma saída (valor negativo)".to_string(),
                    ));
                }
                -txn.amount
            }
            TitleType::Receivable => {
                if txn.amount <= 0 {
                    return Err(DbError::Business(
                        "um título a receber exige uma entrada (valor positivo)".to_string(),
                    ));
                }
                txn.amount
            }
        };
        let remaining = (title.amount - title.paid_amount.max(0)).max(0);
        if amount > remaining {
            return Err(DbError::Business(
                "o valor da transação excede o saldo em aberto do título".to_string(),
            ));
        }
        let tx = self.conn.transaction()?;
        let new_paid = title.paid_amount + amount;
        let new_status = if new_paid >= title.amount {
            "paid"
        } else if new_paid > 0 {
            "partial"
        } else {
            "open"
        };
        tx.execute(
            "UPDATE titles SET paid_amount = ?1, paid_date = ?2, status = ?3, updated_at = ?4 WHERE id = ?5",
            params![new_paid.min(title.amount), txn.date, new_status, now_stamp(), title_id],
        )?;
        tx.execute(
            "UPDATE transactions SET title_id = ?1, reconciled = 1, reconciled_at = ?2, updated_at = ?3 WHERE id = ?4",
            params![title_id, now_stamp(), now_stamp(), transaction_id],
        )?;
        tx.commit()?;
        Ok((
            self.get_title(title_id)?,
            self.get_transaction(transaction_id)?,
        ))
    }

    /// Desfaz a baixa (espelho do `unsettle_transaction` Python).
    pub fn unsettle_transaction(&mut self, transaction_id: i64) -> DbResult<Option<TitleRow>> {
        let txn = self.get_transaction(transaction_id)?;
        self.assert_not_locked(&txn)?;
        let Some(title_id) = txn.title_id else {
            return Ok(None);
        };
        let title = self.get_title(title_id)?;
        let tx = self.conn.transaction()?;
        let new_paid = (title.paid_amount - txn.amount.abs()).max(0);
        let (new_status, paid_date) = if new_paid <= 0 {
            ("open", "")
        } else if new_paid >= title.amount {
            ("paid", title.paid_date.as_str())
        } else {
            ("partial", title.paid_date.as_str())
        };
        tx.execute(
            "UPDATE titles SET paid_amount = ?1, paid_date = ?2, status = ?3, updated_at = ?4 WHERE id = ?5",
            params![new_paid, paid_date, new_status, now_stamp(), title_id],
        )?;
        tx.execute(
            "UPDATE transactions SET title_id = NULL, reconciled = 0, reconciled_at = '', reconcile_session_id = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_stamp(), transaction_id],
        )?;
        tx.commit()?;
        Ok(Some(self.get_title(title_id)?))
    }

    // ---------- investimentos ----------

    fn map_investment_asset(row: &Row<'_>) -> rusqlite::Result<InvestmentAssetRow> {
        Ok(InvestmentAssetRow {
            id: row.get(0)?,
            profile_id: row.get(1)?,
            ticker: row.get(2)?,
            name: row.get(3)?,
            asset_class: row.get(4)?,
            indexator: row.get(5)?,
            contracted_rate: row.get(6)?,
            current_price_cents: row.get(7)?,
            active: row.get::<_, i64>(8)? != 0,
            option_type: row.get(9)?,
            underlying_ticker: row.get(10)?,
            strike_price_cents: row.get(11)?,
            expiry_date: row.get(12)?,
        })
    }

    fn map_investment_event(row: &Row<'_>) -> rusqlite::Result<InvestmentEventRow> {
        let qty_text: String = row.get(5)?;
        let qty_milli = parse_qty_milli(&qty_text).unwrap_or(0);
        Ok(InvestmentEventRow {
            id: row.get(0)?,
            profile_id: row.get(1)?,
            asset_id: row.get(2)?,
            date: row.get(3)?,
            event_type: row.get(4)?,
            qty_text,
            qty_milli,
            unit_price_cents: row.get(6)?,
            amount_cents: row.get(7)?,
            external_id: row.get(8)?,
            notes: row.get(9)?,
        })
    }

    fn asset_core(row: &InvestmentAssetRow) -> money_core::InvestmentAsset {
        money_core::InvestmentAsset {
            id: Some(row.id),
            ticker: row.ticker.clone(),
            asset_class: row.asset_class.clone(),
            name: row.name.clone(),
            indexator: row.indexator.clone(),
            contracted_rate: row.contracted_rate.clone(),
            current_price_cents: row.current_price_cents,
            option_type: row.option_type.clone(),
            underlying_ticker: row.underlying_ticker.clone(),
            strike_price_cents: row.strike_price_cents,
            expiry_date: row.expiry_date.clone(),
            active: row.active,
        }
    }

    fn event_core(row: &InvestmentEventRow) -> money_core::InvestmentEvent {
        money_core::InvestmentEvent {
            id: Some(row.id),
            asset_id: row.asset_id,
            date: IsoDate::parse(&row.date).unwrap_or(IsoDate {
                year: 1900,
                month: 1,
                day: 1,
            }),
            event_type: row.event_type.clone(),
            qty_milli: row.qty_milli,
            unit_price_cents: row.unit_price_cents,
            amount_cents: row.amount_cents,
            external_id: row.external_id.clone(),
            notes: row.notes.clone(),
        }
    }

    pub fn create_investment_asset(
        &self,
        profile_id: Option<i64>,
        asset: &money_core::InvestmentAsset,
    ) -> DbResult<InvestmentAssetRow> {
        asset.validate()?;
        let ticker = norm(&asset.ticker);
        if self
            .list_investment_assets(profile_id, false)?
            .iter()
            .any(|a| norm(&a.ticker) == ticker)
        {
            return Err(DbError::Business(format!(
                "ativo {ticker} já cadastrado neste perfil"
            )));
        }
        self.conn.execute(
            "INSERT INTO investment_assets (profile_id, ticker, name, asset_class, indexator, contracted_rate, current_price, active, option_type, underlying_ticker, strike_price, expiry_date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                profile_id,
                ticker,
                norm(&asset.name),
                asset.asset_class,
                asset.indexator,
                asset.contracted_rate.trim(),
                asset.current_price_cents,
                asset.active as i64,
                norm(&asset.option_type),
                norm(&asset.underlying_ticker),
                asset.strike_price_cents,
                asset.expiry_date.trim(),
            ],
        )?;
        self.get_investment_asset(self.conn.last_insert_rowid())
    }

    pub fn list_investment_assets(
        &self,
        profile_id: Option<i64>,
        active_only: bool,
    ) -> DbResult<Vec<InvestmentAssetRow>> {
        let mut sql = String::from(
            "SELECT id, profile_id, ticker, name, asset_class, indexator, contracted_rate, current_price, active, option_type, underlying_ticker, strike_price, expiry_date
             FROM investment_assets WHERE 1 = 1",
        );
        let mut binds: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(pid) = profile_id {
            binds.push(pid.into());
            sql.push_str(&format!(" AND profile_id = ?{}", binds.len()));
        }
        if active_only {
            sql.push_str(" AND active = 1");
        }
        sql.push_str(" ORDER BY ticker");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params_from_iter(binds.iter()),
            Self::map_investment_asset,
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    pub fn get_investment_asset(&self, asset_id: i64) -> DbResult<InvestmentAssetRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, ticker, name, asset_class, indexator, contracted_rate, current_price, active, option_type, underlying_ticker, strike_price, expiry_date
                 FROM investment_assets WHERE id = ?1",
                params![asset_id],
                Self::map_investment_asset,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("ativo {asset_id} não encontrado")))
    }

    pub fn update_investment_asset(
        &self,
        asset_id: i64,
        asset: &money_core::InvestmentAsset,
    ) -> DbResult<InvestmentAssetRow> {
        self.get_investment_asset(asset_id)?;
        asset.validate()?;
        let ticker = norm(&asset.ticker);
        if self
            .list_investment_assets(None, false)?
            .iter()
            .any(|a| a.id != asset_id && norm(&a.ticker) == ticker && a.profile_id.is_some())
        {
            // Duplicidade apenas dentro do mesmo perfil.
            let current = self.get_investment_asset(asset_id)?;
            let dup = self
                .list_investment_assets(current.profile_id, false)?
                .iter()
                .any(|a| a.id != asset_id && norm(&a.ticker) == ticker);
            if dup {
                return Err(DbError::Business(format!(
                    "ativo {ticker} já cadastrado neste perfil"
                )));
            }
        }
        self.conn.execute(
            "UPDATE investment_assets SET ticker = ?1, name = ?2, asset_class = ?3, indexator = ?4,
             contracted_rate = ?5, current_price = ?6, active = ?7, option_type = ?8, underlying_ticker = ?9, strike_price = ?10, expiry_date = ?11 WHERE id = ?12",
            params![
                ticker,
                norm(&asset.name),
                asset.asset_class,
                asset.indexator,
                asset.contracted_rate.trim(),
                asset.current_price_cents,
                asset.active as i64,
                norm(&asset.option_type),
                norm(&asset.underlying_ticker),
                asset.strike_price_cents,
                asset.expiry_date.trim(),
                asset_id,
            ],
        )?;
        self.get_investment_asset(asset_id)
    }

    pub fn set_asset_current_price(&self, asset_id: i64, price_cents: i64) -> DbResult<()> {
        if price_cents < 0 {
            return Err(DbError::Business(
                "cotação não pode ser negativa".to_string(),
            ));
        }
        self.get_investment_asset(asset_id)?;
        self.conn.execute(
            "UPDATE investment_assets SET current_price = ?1 WHERE id = ?2",
            params![price_cents, asset_id],
        )?;
        Ok(())
    }

    pub fn delete_investment_asset(&self, asset_id: i64) -> DbResult<()> {
        self.get_investment_asset(asset_id)?;
        let events: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM investment_events WHERE asset_id = ?1",
            params![asset_id],
            |row| row.get(0),
        )?;
        if events > 0 {
            return Err(DbError::Business(
                "ativo com eventos não pode ser excluído".to_string(),
            ));
        }
        self.conn.execute(
            "DELETE FROM investment_assets WHERE id = ?1",
            params![asset_id],
        )?;
        Ok(())
    }

    pub fn create_investment_event(
        &self,
        profile_id: Option<i64>,
        event: &money_core::InvestmentEvent,
    ) -> DbResult<(InvestmentEventRow, bool)> {
        event.validate()?;
        let asset = self.get_investment_asset(event.asset_id)?;
        if !event.external_id.trim().is_empty() {
            let existing = self
                .conn
                .query_row(
                    "SELECT id FROM investment_events
                 WHERE (?1 IS NULL OR profile_id = ?1) AND external_id = ?2 LIMIT 1",
                    params![profile_id, event.external_id.trim()],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?;
            if let Some(id) = existing {
                return Ok((self.get_investment_event(id)?, false));
            }
        }
        let mut events: Vec<money_core::InvestmentEvent> = self
            .list_investment_events(event.asset_id)?
            .iter()
            .map(Self::event_core)
            .collect();
        events.push(event.clone());
        money_core::compute_position(&Self::asset_core(&asset), &events)?;
        self.conn.execute(
            "INSERT INTO investment_events (profile_id, asset_id, date, type, qty, unit_price, amount, external_id, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                profile_id,
                event.asset_id,
                event.date.to_string(),
                event.event_type,
                format_qty_milli(event.qty_milli),
                event.unit_price_cents,
                event.amount_cents,
                norm(&event.external_id),
                norm(&event.notes),
            ],
        )?;
        Ok((
            self.get_investment_event(self.conn.last_insert_rowid())?,
            true,
        ))
    }

    pub fn get_investment_event(&self, event_id: i64) -> DbResult<InvestmentEventRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, asset_id, date, type, qty, unit_price, amount, external_id, notes
                 FROM investment_events WHERE id = ?1",
                params![event_id],
                Self::map_investment_event,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("evento {event_id} não encontrado")))
    }

    pub fn list_investment_events(&self, asset_id: i64) -> DbResult<Vec<InvestmentEventRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, profile_id, asset_id, date, type, qty, unit_price, amount, external_id, notes
             FROM investment_events WHERE asset_id = ?1 ORDER BY date, id",
        )?;
        let rows = stmt.query_map(params![asset_id], Self::map_investment_event)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    pub fn delete_investment_event(&self, event_id: i64) -> DbResult<()> {
        let event = self.get_investment_event(event_id)?;
        let asset = self.get_investment_asset(event.asset_id)?;
        let remaining: Vec<money_core::InvestmentEvent> = self
            .list_investment_events(event.asset_id)?
            .iter()
            .filter(|e| e.id != event_id)
            .map(Self::event_core)
            .collect();
        money_core::compute_position(&Self::asset_core(&asset), &remaining)?;
        self.conn.execute(
            "DELETE FROM investment_events WHERE id = ?1",
            params![event_id],
        )?;
        Ok(())
    }

    pub fn investment_position(&self, asset_id: i64) -> DbResult<InvestmentPositionRow> {
        let asset = self.get_investment_asset(asset_id)?;
        let core_asset = Self::asset_core(&asset);
        let events: Vec<money_core::InvestmentEvent> = self
            .list_investment_events(asset_id)?
            .iter()
            .map(Self::event_core)
            .collect();
        let pos = money_core::compute_position(&core_asset, &events)?;
        let (market_value_cents, market_is_cost) = if pos.qty_milli <= 0 {
            (None, false)
        } else if core_asset.is_variable() {
            (
                asset
                    .current_price_cents
                    .map(|price| money_core::line_total_cents(pos.qty_milli, price)),
                false,
            )
        } else {
            (Some(pos.cost_basis_cents), true)
        };
        Ok(InvestmentPositionRow {
            asset_id: asset.id,
            ticker: asset.ticker.clone(),
            name: asset.name.clone(),
            asset_class: asset.asset_class.clone(),
            indexator: asset.indexator.clone(),
            current_price_cents: asset.current_price_cents,
            option_type: asset.option_type.clone(),
            underlying_ticker: asset.underlying_ticker.clone(),
            strike_price_cents: asset.strike_price_cents,
            expiry_date: asset.expiry_date.clone(),
            qty_milli: pos.qty_milli,
            avg_cost_milli_cents: pos.avg_cost_milli_cents,
            cost_basis_cents: pos.cost_basis_cents,
            market_value_cents,
            unrealized_gain_cents: market_value_cents.map(|m| m - pos.cost_basis_cents),
            realized_gain_cents: pos.realized_gain_cents,
            income_cents: pos.income_cents,
            market_is_cost,
        })
    }

    pub fn investment_portfolio(&self, profile_id: Option<i64>) -> DbResult<PortfolioSummary> {
        let mut positions = Vec::new();
        for asset in self.list_investment_assets(profile_id, false)? {
            positions.push(self.investment_position(asset.id)?);
        }
        let mut allocation_map: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        for pos in &positions {
            if let Some(market) = pos.market_value_cents {
                *allocation_map.entry(pos.asset_class.clone()).or_insert(0) += market;
            }
        }
        Ok(PortfolioSummary {
            total_cost_cents: positions.iter().map(|p| p.cost_basis_cents).sum(),
            total_market_cents: positions.iter().filter_map(|p| p.market_value_cents).sum(),
            total_unrealized_cents: positions
                .iter()
                .filter_map(|p| p.unrealized_gain_cents)
                .sum(),
            total_realized_cents: positions.iter().map(|p| p.realized_gain_cents).sum(),
            total_income_cents: positions.iter().map(|p| p.income_cents).sum(),
            allocation: allocation_map
                .into_iter()
                .map(|(asset_class, market_value_cents)| AllocationLine {
                    asset_class,
                    market_value_cents,
                })
                .collect(),
            positions,
        })
    }

    // ---------- planejamento (orcamentos por categoria) ----------

    pub fn set_budget(
        &self,
        profile_id: Option<i64>,
        year: i64,
        month: i64,
        category_id: i64,
        planned: i64,
    ) -> DbResult<()> {
        if !(1..=12).contains(&month) {
            return Err(DbError::Business("mês do orçamento inválido".to_string()));
        }
        if planned < 0 {
            return Err(DbError::Business(
                "valor planejado não pode ser negativo".to_string(),
            ));
        }
        self.get_category(category_id)?;
        self.conn.execute(
            "INSERT INTO budgets (profile_id, year, month, category_id, planned)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(profile_id, year, month, category_id)
             DO UPDATE SET planned = excluded.planned",
            params![profile_id, year, month, category_id, planned],
        )?;
        Ok(())
    }

    pub fn set_annual_budget(
        &self,
        profile_id: Option<i64>,
        year: i64,
        category_id: i64,
        annual_planned: i64,
    ) -> DbResult<()> {
        if annual_planned < 0 {
            return Err(DbError::Business(
                "valor planejado não pode ser negativo".to_string(),
            ));
        }
        self.get_category(category_id)?;
        self.conn.execute(
            "INSERT INTO annual_budgets (profile_id, year, category_id, annual_planned)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(profile_id, year, category_id)
             DO UPDATE SET annual_planned = excluded.annual_planned",
            params![profile_id, year, category_id, annual_planned],
        )?;
        Ok(())
    }

    fn actual_by_category(
        &self,
        profile_id: Option<i64>,
        year: i64,
        month: i64,
    ) -> DbResult<std::collections::BTreeMap<i64, i64>> {
        let start = format!("{year:04}-{month:02}-01");
        let end = format!("{year:04}-{month:02}-31");
        let categories = self.list_categories(profile_id, None)?;
        let parents: std::collections::HashMap<i64, Option<i64>> =
            categories.iter().map(|c| (c.id, c.parent_id)).collect();
        let mut direct: std::collections::BTreeMap<i64, i64> = std::collections::BTreeMap::new();
        for txn in self.list_transactions(profile_id, None, Some(&start), Some(&end))? {
            if txn.transfer_account_id.is_some() {
                continue;
            }
            if !txn.splits.is_empty() {
                for split in &txn.splits {
                    *direct.entry(split.category_id).or_insert(0) += split.amount.abs();
                }
            } else if let Some(cat) = txn.category_id {
                *direct.entry(cat).or_insert(0) += txn.amount.abs();
            }
        }
        Ok(money_core::rollup_totals(&direct, &parents))
    }

    pub fn budget_report(
        &self,
        profile_id: Option<i64>,
        year: i64,
        month: i64,
        kind: &str,
    ) -> DbResult<Vec<BudgetLine>> {
        let kind_parsed = CategoryKind::parse(kind)?;
        let annual_planned: std::collections::HashMap<i64, i64> = {
            let mut stmt = self.conn.prepare(
                "SELECT category_id, annual_planned FROM annual_budgets
                 WHERE year = ?2 AND (?1 IS NULL OR profile_id = ?1)",
            )?;
            let rows = stmt.query_map(params![profile_id, year], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let monthly_planned: std::collections::HashMap<i64, i64> = {
            let mut stmt = self.conn.prepare(
                "SELECT category_id, planned FROM budgets
                 WHERE year = ?2 AND month = ?3 AND (?1 IS NULL OR profile_id = ?1)",
            )?;
            let rows = stmt.query_map(params![profile_id, year, month], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let actual = self.actual_by_category(profile_id, year, month)?;
        let mut annual_actual: std::collections::BTreeMap<i64, i64> =
            std::collections::BTreeMap::new();
        for m in 1..=12 {
            for (cat, value) in self.actual_by_category(profile_id, year, m)? {
                *annual_actual.entry(cat).or_insert(0) += value;
            }
        }
        let mut result = Vec::new();
        for cat in self.list_categories(profile_id, Some(kind_parsed))? {
            let ap = annual_planned.get(&cat.id).copied().unwrap_or(0);
            let planned = match monthly_planned.get(&cat.id) {
                Some(value) => *value,
                None => money_core::monthly_share(ap, month as u32).unwrap_or(0),
            };
            let actual_value = actual.get(&cat.id).copied().unwrap_or(0);
            if ap == 0 && planned == 0 && actual_value == 0 {
                continue;
            }
            let annual_actual_value = annual_actual.get(&cat.id).copied().unwrap_or(0);
            result.push(BudgetLine {
                category_id: cat.id,
                name: cat.name.clone(),
                kind: cat.kind.clone(),
                planned,
                actual: actual_value,
                remaining: planned - actual_value,
                annual_planned: ap,
                annual_actual: annual_actual_value,
                annual_remaining: ap - annual_actual_value,
            });
        }
        Ok(result)
    }

    // ---------- cartão de crédito ----------

    fn map_card_invoice(row: &Row<'_>) -> rusqlite::Result<CardInvoiceRow> {
        Ok(CardInvoiceRow {
            id: row.get(0)?,
            profile_id: row.get(1)?,
            account_id: row.get(2)?,
            period_start: row.get(3)?,
            period_end: row.get(4)?,
            due_date: row.get(5)?,
        })
    }

    pub fn get_card_invoice(&self, invoice_id: i64) -> DbResult<CardInvoiceRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, account_id, period_start, period_end, due_date
                 FROM card_invoices WHERE id = ?1",
                params![invoice_id],
                Self::map_card_invoice,
            )
            .optional()?
            .ok_or_else(|| {
                DbError::NotFound(format!("fatura de cartão {invoice_id} não encontrada"))
            })
    }

    pub fn get_or_create_card_invoice(
        &self,
        profile_id: Option<i64>,
        account_id: i64,
        period_start: &str,
        period_end: &str,
        due_date: &str,
    ) -> DbResult<CardInvoiceRow> {
        let existing = self
            .conn
            .query_row(
                "SELECT id FROM card_invoices WHERE account_id = ?1 AND period_end = ?2 LIMIT 1",
                params![account_id, period_end],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return self.get_card_invoice(id);
        }
        self.conn.execute(
            "INSERT INTO card_invoices (profile_id, account_id, period_start, period_end, due_date)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![profile_id, account_id, period_start, period_end, due_date],
        )?;
        self.get_card_invoice(self.conn.last_insert_rowid())
    }

    pub fn list_card_invoices(
        &self,
        profile_id: Option<i64>,
        account_id: Option<i64>,
    ) -> DbResult<Vec<CardInvoiceRow>> {
        let mut sql = String::from(
            "SELECT id, profile_id, account_id, period_start, period_end, due_date FROM card_invoices WHERE 1 = 1",
        );
        let mut binds: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(pid) = profile_id {
            binds.push(pid.into());
            sql.push_str(&format!(" AND profile_id = ?{}", binds.len()));
        }
        if let Some(acc) = account_id {
            binds.push(acc.into());
            sql.push_str(&format!(" AND account_id = ?{}", binds.len()));
        }
        sql.push_str(" ORDER BY period_end DESC, id DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params_from_iter(binds.iter()),
            Self::map_card_invoice,
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    fn card_invoice_titles(&self, invoice_id: i64) -> DbResult<Vec<TitleRow>> {
        Ok(self
            .list_titles(None, None)?
            .into_iter()
            .filter(|t| t.card_invoice_id == Some(invoice_id))
            .collect())
    }

    pub fn card_invoice_summary(&self, invoice_id: i64) -> DbResult<CardInvoiceSummary> {
        let invoice = self.get_card_invoice(invoice_id)?;
        let account = self.get_account(invoice.account_id).ok();
        let titles = self.card_invoice_titles(invoice_id)?;
        let active: Vec<&TitleRow> = titles.iter().filter(|t| t.status != "cancelled").collect();
        let total_amount: i64 = active.iter().map(|t| t.amount).sum();
        let paid_amount: i64 = active.iter().map(|t| t.paid_amount.max(0)).sum();
        let remaining_amount: i64 = active
            .iter()
            .filter(|t| matches!(t.status.as_str(), "open" | "partial"))
            .map(|t| (t.amount - t.paid_amount.max(0)).max(0))
            .sum();
        let today = Local::now().format("%Y-%m-%d").to_string();
        let status = if !active.is_empty() && remaining_amount == 0 {
            "paid"
        } else if today.as_str() > invoice.period_end.as_str() {
            "closed"
        } else {
            "open"
        };
        let overdue = remaining_amount > 0 && invoice.due_date.as_str() < today.as_str();
        Ok(CardInvoiceSummary {
            id: invoice.id,
            account_id: invoice.account_id,
            account_name: account.map(|a| a.name).unwrap_or_default(),
            period_start: invoice.period_start.clone(),
            period_end: invoice.period_end.clone(),
            due_date: invoice.due_date.clone(),
            status: status.to_string(),
            overdue,
            total_amount,
            paid_amount,
            remaining_amount,
            titles: titles
                .iter()
                .map(|t| CardTitleLine {
                    id: t.id,
                    description: t.description.clone(),
                    amount: t.amount,
                    paid_amount: t.paid_amount,
                    remaining: (t.amount - t.paid_amount.max(0)).max(0),
                    due_date: t.due_date.clone(),
                    status: t.status.clone(),
                    installment_no: t.installment_no,
                    installment_total: t.installment_total,
                })
                .collect(),
        })
    }

    pub fn list_card_invoice_summaries(
        &self,
        profile_id: Option<i64>,
        account_id: Option<i64>,
    ) -> DbResult<Vec<CardInvoiceSummary>> {
        let mut result = Vec::new();
        for invoice in self.list_card_invoices(profile_id, account_id)? {
            result.push(self.card_invoice_summary(invoice.id)?);
        }
        Ok(result)
    }

    /// Limite comprometido: saldo em aberto das parcelas de todas as faturas do cartão.
    pub fn committed_for_account(&self, account_id: i64) -> DbResult<i64> {
        let mut total: i64 = 0;
        for invoice in self.list_card_invoices(None, Some(account_id))? {
            for title in self.card_invoice_titles(invoice.id)? {
                if matches!(title.status.as_str(), "open" | "partial") {
                    total += (title.amount - title.paid_amount.max(0)).max(0);
                }
            }
        }
        Ok(total)
    }

    /// Compra no cartão (à vista ou parcelada): uma fatura por parcela e um
    /// título a pagar por parcela, sem `account_id` no título.
    pub fn create_card_purchase(
        &mut self,
        profile_id: Option<i64>,
        input: &CardPurchaseInput,
    ) -> DbResult<Vec<CardInvoiceSummary>> {
        let account_id = input.account_id;
        let installments = input.installments;
        let account = self.get_account(account_id)?;
        if account.account_type != "credit" {
            return Err(DbError::Business(
                "a conta não é um cartão de crédito".to_string(),
            ));
        }
        let closing_day = account.closing_day.ok_or_else(|| {
            DbError::Business("defina o dia de fechamento do cartão na conta".to_string())
        })?;
        let purchase = IsoDate::parse(&input.date).map_err(DbError::from)?;
        let amounts = money_core::installment_amounts(input.amount_cents, installments)
            .map_err(DbError::from)?;
        if let Some(cat) = input.category_id {
            self.get_category(cat)?;
        }
        let description = norm(if input.description.trim().is_empty() {
            "Compra no cartão"
        } else {
            &input.description
        });
        let recurrence_id = if installments > 1 {
            format!("CARD{}-{}", account_id, Local::now().timestamp_millis())
        } else {
            String::new()
        };
        let mut invoice_ids: Vec<i64> = Vec::new();
        for (index, amount) in amounts.iter().enumerate() {
            let index = index as i64;
            let (cycle_start, cycle_end) =
                money_core::cycle_for_parcel(purchase, closing_day, index);
            let due = money_core::due_for_cycle(cycle_end, account.due_day);
            let invoice = self.get_or_create_card_invoice(
                profile_id,
                account_id,
                &cycle_start.to_string(),
                &cycle_end.to_string(),
                &due.to_string(),
            )?;
            if !invoice_ids.contains(&invoice.id) {
                invoice_ids.push(invoice.id);
            }
            let suffix = if installments > 1 {
                format!(" ({}/{})", index + 1, installments)
            } else {
                String::new()
            };
            self.create_title(
                profile_id,
                &Title {
                    id: None,
                    title_type: TitleType::Payable,
                    description: format!("{description}{suffix}"),
                    amount: *amount,
                    due_date: due,
                    status: TitleStatus::Open,
                    account_id: None,
                    category_id: input.category_id,
                    cost_center_id: None,
                    notes: String::new(),
                    paid_date: String::new(),
                    paid_amount: 0,
                    favorecido: String::new(),
                    favorecido_id: None,
                    invoice_id: None,
                    card_invoice_id: Some(invoice.id),
                    installment_no: index + 1,
                    installment_total: installments,
                    recurrence_id: recurrence_id.clone(),
                    recurrence_kind: if installments > 1 {
                        "other".to_string()
                    } else {
                        String::new()
                    },
                    recurrence_interval: if installments > 1 {
                        "monthly".to_string()
                    } else {
                        String::new()
                    },
                    updated_at: String::new(),
                },
            )?;
        }
        let mut result = Vec::new();
        for id in invoice_ids {
            result.push(self.card_invoice_summary(id)?);
        }
        Ok(result)
    }

    /// Baixa integral da fatura: um débito por parcela na conta de origem.
    pub fn pay_card_invoice(
        &mut self,
        card_invoice_id: i64,
        bank_account_id: i64,
        paid_date: Option<&str>,
    ) -> DbResult<CardInvoiceSummary> {
        let invoice = self.get_card_invoice(card_invoice_id)?;
        let bank = self.get_account(bank_account_id)?;
        if bank.id == invoice.account_id {
            return Err(DbError::Business(
                "a conta de origem não pode ser o próprio cartão".to_string(),
            ));
        }
        let paid_on = match paid_date {
            Some(text) if !text.trim().is_empty() => IsoDate::parse(text.trim())
                .map_err(DbError::from)?
                .to_string(),
            _ => Local::now().format("%Y-%m-%d").to_string(),
        };
        let card = self.get_account(invoice.account_id)?;
        let profile_id = invoice.profile_id;
        for title in self.card_invoice_titles(card_invoice_id)? {
            if !matches!(title.status.as_str(), "open" | "partial") {
                continue;
            }
            let remaining = (title.amount - title.paid_amount.max(0)).max(0);
            if remaining <= 0 {
                continue;
            }
            let txn = self.create_transaction(
                profile_id,
                &Transaction {
                    id: None,
                    date: IsoDate::parse(&paid_on).map_err(DbError::from)?,
                    account_id: bank_account_id,
                    amount: -remaining,
                    description: format!(
                        "Fatura cartão {} #{} — {}",
                        card.name, card_invoice_id, title.description
                    ),
                    category_id: title.category_id,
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
                },
            )?;
            self.settle_title(title.id, txn.id)?;
        }
        self.card_invoice_summary(card_invoice_id)
    }

    /// Lançamentos de saída ainda não vinculados a título (candidatos a
    /// pagamento de fatura de cartão já lançados na conta).
    pub fn unlinked_outgoing_transactions(
        &self,
        profile_id: Option<i64>,
        account_id: i64,
    ) -> DbResult<Vec<TransactionRow>> {
        let mut txns = self.list_transactions(profile_id, Some(account_id), None, None)?;
        // Alem de nao vinculados, exclui lancamentos travados por uma
        // sessao de conciliacao fechada (nao podem ser alterados/baixados).
        txns.retain(|t| t.amount < 0 && t.title_id.is_none() && self.assert_not_locked(t).is_ok());
        txns.reverse();
        txns.truncate(50);
        Ok(txns)
    }

    /// Relaciona um lançamento de saída já existente na conta de origem ao
    /// pagamento da fatura: aloca o valor às parcelas em aberto (na ordem).
    /// Se cobrir uma só parcela, o próprio lançamento é vinculado a ela;
    /// se cobrir várias, é dividido em um lançamento por parcela (mesma
    /// data/conta, total preservado). Valor maior que o saldo é recusado.
    pub fn pay_card_invoice_with_transaction(
        &mut self,
        card_invoice_id: i64,
        transaction_id: i64,
    ) -> DbResult<CardInvoiceSummary> {
        let invoice = self.get_card_invoice(card_invoice_id)?;
        let txn = self.get_transaction(transaction_id)?;
        if txn.account_id == invoice.account_id {
            return Err(DbError::Business(
                "o lançamento não pode ser da própria conta do cartão".to_string(),
            ));
        }
        if txn.title_id.is_some() {
            return Err(DbError::Business(
                "o lançamento já está vinculado a outro título".to_string(),
            ));
        }
        if txn.amount >= 0 {
            return Err(DbError::Business(
                "o lançamento precisa ser uma saída (valor negativo)".to_string(),
            ));
        }
        let available = -txn.amount;
        let mut allocations: Vec<(i64, i64, String, Option<i64>)> = Vec::new();
        let mut remaining_total: i64 = 0;
        for title in self.card_invoice_titles(card_invoice_id)? {
            if !matches!(title.status.as_str(), "open" | "partial") {
                continue;
            }
            let remaining = (title.amount - title.paid_amount.max(0)).max(0);
            remaining_total += remaining;
            allocations.push((
                title.id,
                remaining,
                title.description.clone(),
                title.category_id,
            ));
        }
        if remaining_total <= 0 {
            return Err(DbError::Business("fatura sem saldo em aberto".to_string()));
        }
        if available > remaining_total {
            return Err(DbError::Business(format!(
                "o lançamento ({}) é maior que o saldo da fatura ({}); quite parcela a parcela no Extrato ou lance um pagamento específico",
                money_core::format_brl(available),
                money_core::format_brl(remaining_total)
            )));
        }
        // Aloca na ordem das parcelas (lista ja vem por vencimento/id).
        let mut to_allocate = available;
        let mut plan: Vec<(i64, i64, String, Option<i64>)> = Vec::new();
        for (title_id, remaining, description, category_id) in allocations {
            if to_allocate <= 0 {
                break;
            }
            let alloc = remaining.min(to_allocate);
            plan.push((title_id, alloc, description, category_id));
            to_allocate -= alloc;
        }

        if plan.len() == 1 && plan[0].1 == available {
            // Um titulo so: vincula o proprio lancamento (sem dividir).
            self.settle_title(plan[0].0, transaction_id)?;
            return self.card_invoice_summary(card_invoice_id);
        }

        let card = self.get_account(invoice.account_id)?;
        let profile_id = invoice.profile_id;
        let paid_date = IsoDate::parse(&txn.date).map_err(DbError::from)?;
        self.delete_transaction(transaction_id)?;
        for (title_id, alloc, description, category_id) in &plan {
            let label: String = format!(
                "Fatura cartão {} #{} — {}",
                card.name, card_invoice_id, description
            )
            .chars()
            .take(240)
            .collect();
            let created = self.create_transaction(
                profile_id,
                &Transaction {
                    id: None,
                    date: paid_date,
                    account_id: txn.account_id,
                    amount: -*alloc,
                    description: label,
                    category_id: *category_id,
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
                },
            )?;
            self.settle_title(*title_id, created.id)?;
        }
        self.card_invoice_summary(card_invoice_id)
    }

    // ---------- negócio: favorecidos, catálogo, faturas e horas ----------

    pub fn create_favorecido(
        &self,
        profile_id: Option<i64>,
        favorecido: &Favorecido,
    ) -> DbResult<FavorecidoRow> {
        favorecido.validate()?;
        self.conn.execute(
            "INSERT INTO favorecidos (profile_id, name, kind, document, phone, email, notes, active, payment_terms_days, credit_limit)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                profile_id,
                norm(&favorecido.name),
                favorecido.kind,
                norm(&favorecido.document),
                norm(&favorecido.phone),
                favorecido.email.trim().to_uppercase(),
                norm(&favorecido.notes),
                favorecido.active as i64,
                favorecido.payment_terms_days,
                favorecido.credit_limit,
            ],
        )?;
        self.get_favorecido(self.conn.last_insert_rowid())
    }

    pub fn get_favorecido(&self, favorecido_id: i64) -> DbResult<FavorecidoRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, name, kind, document, phone, email, notes, active, payment_terms_days, credit_limit
                 FROM favorecidos WHERE id = ?1",
                params![favorecido_id],
                map_favorecido,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("favorecido {favorecido_id} não encontrado")))
    }

    pub fn list_favorecidos(
        &self,
        profile_id: Option<i64>,
        active_only: bool,
    ) -> DbResult<Vec<FavorecidoRow>> {
        let mut stmt = match (profile_id, active_only) {
            (Some(_), true) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, document, phone, email, notes, active, payment_terms_days, credit_limit
                 FROM favorecidos WHERE profile_id = ?1 AND active = 1 ORDER BY name",
            )?,
            (Some(_), false) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, document, phone, email, notes, active, payment_terms_days, credit_limit
                 FROM favorecidos WHERE profile_id = ?1 ORDER BY name",
            )?,
            (None, true) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, document, phone, email, notes, active, payment_terms_days, credit_limit
                 FROM favorecidos WHERE active = 1 ORDER BY name",
            )?,
            (None, false) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, document, phone, email, notes, active, payment_terms_days, credit_limit
                 FROM favorecidos ORDER BY name",
            )?,
        };
        let rows = match (profile_id, active_only) {
            (Some(pid), true) => stmt.query_map(params![pid], map_favorecido)?,
            (Some(pid), false) => stmt.query_map(params![pid], map_favorecido)?,
            (None, true) => stmt.query_map([], map_favorecido)?,
            (None, false) => stmt.query_map([], map_favorecido)?,
        };
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    pub fn update_favorecido(
        &self,
        favorecido_id: i64,
        favorecido: &Favorecido,
    ) -> DbResult<FavorecidoRow> {
        self.get_favorecido(favorecido_id)?;
        favorecido.validate()?;
        self.conn.execute(
            "UPDATE favorecidos SET name = ?1, kind = ?2, document = ?3, phone = ?4, email = ?5,
             notes = ?6, active = ?7, payment_terms_days = ?8, credit_limit = ?9 WHERE id = ?10",
            params![
                norm(&favorecido.name),
                favorecido.kind,
                norm(&favorecido.document),
                norm(&favorecido.phone),
                favorecido.email.trim().to_uppercase(),
                norm(&favorecido.notes),
                favorecido.active as i64,
                favorecido.payment_terms_days,
                favorecido.credit_limit,
                favorecido_id,
            ],
        )?;
        self.get_favorecido(favorecido_id)
    }

    pub fn delete_favorecido(&self, favorecido_id: i64) -> DbResult<()> {
        self.get_favorecido(favorecido_id)?;
        let referenced: i64 = self.conn.query_row(
            "SELECT (SELECT COUNT(*) FROM titles WHERE favorecido_id = ?1)
             + (SELECT COUNT(*) FROM invoices WHERE favorecido_id = ?1)
             + (SELECT COUNT(*) FROM time_entries WHERE favorecido_id = ?1)",
            params![favorecido_id],
            |row| row.get(0),
        )?;
        if referenced > 0 {
            return Err(DbError::Business(
                "favorecido está vinculado a títulos, faturas ou horas e não pode ser excluído"
                    .into(),
            ));
        }
        self.conn.execute(
            "DELETE FROM favorecidos WHERE id = ?1",
            params![favorecido_id],
        )?;
        Ok(())
    }

    pub fn create_catalog_item(
        &self,
        profile_id: Option<i64>,
        item: &CatalogItem,
    ) -> DbResult<CatalogItemRow> {
        item.validate()?;
        self.conn.execute(
            "INSERT INTO catalog_items (profile_id, name, kind, unit_price, unit, description, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, stock_qty, min_stock, active, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38, ?39, ?40)",
            params![
                profile_id,
                norm(&item.name),
                item.kind,
                item.unit_price,
                norm(if item.unit.trim().is_empty() { "UN" } else { &item.unit }),
                norm(&item.description),
                item.tax_code.trim().to_uppercase(),
                digits_only(&item.cnae_code),
                item.service_code.trim().to_uppercase(),
                item.lc116_item.trim().to_uppercase(),
                item.nbs_code.trim().to_uppercase(),
                item.iss_rate_bp,
                digits_only(&item.ncm),
                digits_only(&item.cest),
                digits_only(&item.cfop),
                item.tax_regime_code.trim().to_uppercase(),
                if item.tax_origin.trim().is_empty() { "0".to_string() } else { item.tax_origin.trim().to_string() },
                item.icms_rate_bp,
                item.ipi_rate_bp,
                item.pis_rate_bp,
                item.cofins_rate_bp,
                format_qty_milli(item.stock_qty_milli),
                format_qty_milli(item.min_stock_milli),
                item.active as i64,
                digits_only(&item.gtin),
                norm(&item.sku),
                if item.iss_exigibility.trim().is_empty() { "1".to_string() } else { item.iss_exigibility.trim().to_string() },
                digits_only(&item.service_municipality_code),
                digits_only(&item.pis_cst),
                digits_only(&item.cofins_cst),
                digits_only(&item.c_class_trib),
                item.ibs_rate_bp,
                item.cbs_rate_bp,
                digits_only(&item.cst_ibs_cbs),
                item.ibs_uf_rate_bp,
                item.ibs_mun_rate_bp,
                item.ibs_cbs_bc_reduction_bp,
                item.ibs_cbs_aliquot_reduction_bp,
                digits_only(&item.ibs_cbs_presumed_credit_code),
                item.ibs_cbs_presumed_credit_bp,
            ],
        )?;
        self.get_catalog_item(self.conn.last_insert_rowid())
    }

    pub fn get_catalog_item(&self, item_id: i64) -> DbResult<CatalogItemRow> {
        self.conn
            .query_row(
                "SELECT id, profile_id, name, kind, unit_price, unit, description, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, stock_qty, min_stock, active, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp
                 FROM catalog_items WHERE id = ?1",
                params![item_id],
                map_catalog_item,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("item {item_id} não encontrado")))
    }

    pub fn list_catalog_items(
        &self,
        profile_id: Option<i64>,
        active_only: bool,
    ) -> DbResult<Vec<CatalogItemRow>> {
        let mut stmt = match (profile_id, active_only) {
            (Some(_), true) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, unit_price, unit, description, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, stock_qty, min_stock, active, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp
                 FROM catalog_items WHERE profile_id = ?1 AND active = 1 ORDER BY name",
            )?,
            (Some(_), false) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, unit_price, unit, description, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, stock_qty, min_stock, active, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp
                 FROM catalog_items WHERE profile_id = ?1 ORDER BY name",
            )?,
            (None, true) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, unit_price, unit, description, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, stock_qty, min_stock, active, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp
                 FROM catalog_items WHERE active = 1 ORDER BY name",
            )?,
            (None, false) => self.conn.prepare(
                "SELECT id, profile_id, name, kind, unit_price, unit, description, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, stock_qty, min_stock, active, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp
                 FROM catalog_items ORDER BY name",
            )?,
        };
        let rows = match (profile_id, active_only) {
            (Some(pid), _) => stmt.query_map(params![pid], map_catalog_item)?,
            (None, _) => stmt.query_map([], map_catalog_item)?,
        };
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }

    pub fn update_catalog_item(
        &self,
        item_id: i64,
        item: &CatalogItem,
    ) -> DbResult<CatalogItemRow> {
        self.get_catalog_item(item_id)?;
        item.validate()?;
        self.conn.execute(
            "UPDATE catalog_items SET name = ?1, kind = ?2, unit_price = ?3, unit = ?4,
             description = ?5, tax_code = ?6, cnae_code = ?7, service_code = ?8, lc116_item = ?9, nbs_code = ?10, iss_rate_bp = ?11, ncm = ?12, cest = ?13, cfop = ?14, tax_regime_code = ?15, tax_origin = ?16, icms_rate_bp = ?17, ipi_rate_bp = ?18, pis_rate_bp = ?19, cofins_rate_bp = ?20, stock_qty = ?21, min_stock = ?22, active = ?23, gtin = ?24, sku = ?25, iss_exigibility = ?26, service_municipality_code = ?27, pis_cst = ?28, cofins_cst = ?29, c_class_trib = ?30, ibs_rate_bp = ?31, cbs_rate_bp = ?32, cst_ibs_cbs = ?33, ibs_uf_rate_bp = ?34, ibs_mun_rate_bp = ?35, ibs_cbs_bc_reduction_bp = ?36, ibs_cbs_aliquot_reduction_bp = ?37, ibs_cbs_presumed_credit_code = ?38, ibs_cbs_presumed_credit_bp = ?39 WHERE id = ?40",
            params![
                norm(&item.name),
                item.kind,
                item.unit_price,
                norm(if item.unit.trim().is_empty() { "UN" } else { &item.unit }),
                norm(&item.description),
                item.tax_code.trim().to_uppercase(),
                digits_only(&item.cnae_code),
                item.service_code.trim().to_uppercase(),
                item.lc116_item.trim().to_uppercase(),
                item.nbs_code.trim().to_uppercase(),
                item.iss_rate_bp,
                digits_only(&item.ncm),
                digits_only(&item.cest),
                digits_only(&item.cfop),
                item.tax_regime_code.trim().to_uppercase(),
                if item.tax_origin.trim().is_empty() { "0".to_string() } else { item.tax_origin.trim().to_string() },
                item.icms_rate_bp,
                item.ipi_rate_bp,
                item.pis_rate_bp,
                item.cofins_rate_bp,
                format_qty_milli(item.stock_qty_milli),
                format_qty_milli(item.min_stock_milli),
                item.active as i64,
                digits_only(&item.gtin),
                norm(&item.sku),
                if item.iss_exigibility.trim().is_empty() { "1".to_string() } else { item.iss_exigibility.trim().to_string() },
                digits_only(&item.service_municipality_code),
                digits_only(&item.pis_cst),
                digits_only(&item.cofins_cst),
                digits_only(&item.c_class_trib),
                item.ibs_rate_bp,
                item.cbs_rate_bp,
                digits_only(&item.cst_ibs_cbs),
                item.ibs_uf_rate_bp,
                item.ibs_mun_rate_bp,
                item.ibs_cbs_bc_reduction_bp,
                item.ibs_cbs_aliquot_reduction_bp,
                digits_only(&item.ibs_cbs_presumed_credit_code),
                item.ibs_cbs_presumed_credit_bp,
                item_id,
            ],
        )?;
        self.get_catalog_item(item_id)
    }

    pub fn delete_catalog_item(&self, item_id: i64) -> DbResult<()> {
        self.get_catalog_item(item_id)?;
        let referenced: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM invoice_items WHERE catalog_item_id = ?1",
            params![item_id],
            |row| row.get(0),
        )?;
        if referenced > 0 {
            return Err(DbError::Business(
                "item está vinculado a itens de fatura e não pode ser excluído".into(),
            ));
        }
        self.conn
            .execute("DELETE FROM catalog_items WHERE id = ?1", params![item_id])?;
        Ok(())
    }

    pub fn adjust_catalog_stock(&self, item_id: i64, delta_milli: i64) -> DbResult<CatalogItemRow> {
        let item = self.get_catalog_item(item_id)?;
        let current = parse_qty_milli(&item.stock_qty).map_err(DbError::Business)?;
        self.conn.execute(
            "UPDATE catalog_items SET stock_qty = ?1 WHERE id = ?2",
            params![format_qty_milli(current + delta_milli), item_id],
        )?;
        self.get_catalog_item(item_id)
    }

    pub fn create_time_entry(
        &self,
        profile_id: Option<i64>,
        entry: &TimeEntry,
    ) -> DbResult<TimeEntry> {
        entry.validate()?;
        if let Some(fav) = entry.favorecido_id {
            self.get_favorecido(fav)?;
        }
        self.conn.execute(
            "INSERT INTO time_entries (profile_id, favorecido_id, cost_center_id, description, work_date, hours, hourly_rate, invoice_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![
                profile_id,
                entry.favorecido_id,
                entry.cost_center_id,
                norm(&entry.description),
                entry.work_date.to_string(),
                format_qty_milli(entry.hours_milli),
                entry.hourly_rate,
            ],
        )?;
        self.get_time_entry(self.conn.last_insert_rowid())
    }

    pub fn get_time_entry(&self, entry_id: i64) -> DbResult<TimeEntry> {
        self.conn
            .query_row(
                "SELECT description, work_date, hours, hourly_rate, favorecido_id, cost_center_id, invoice_id
                 FROM time_entries WHERE id = ?1",
                params![entry_id],
                |row| {
                    let hours_text: String = row.get(2)?;
                    Ok(TimeEntry {
                        id: Some(entry_id),
                        description: row.get(0)?,
                        work_date: IsoDate::parse(&row.get::<_, String>(1)?)
                            .unwrap_or(IsoDate { year: 2026, month: 1, day: 1 }),
                        hours_milli: parse_qty_milli(&hours_text).unwrap_or(0),
                        hourly_rate: row.get(3)?,
                        favorecido_id: row.get(4)?,
                        cost_center_id: row.get(5)?,
                        invoice_id: row.get(6)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("apontamento {entry_id} não encontrado")))
    }

    pub fn list_time_entries(
        &self,
        profile_id: Option<i64>,
        unbilled_only: bool,
    ) -> DbResult<Vec<TimeEntry>> {
        let ids: Vec<i64> = {
            let mut stmt = match (profile_id, unbilled_only) {
                (Some(_), true) => self.conn.prepare(
                    "SELECT id FROM time_entries WHERE profile_id = ?1 AND invoice_id IS NULL ORDER BY work_date, id",
                )?,
                (Some(_), false) => self.conn.prepare(
                    "SELECT id FROM time_entries WHERE profile_id = ?1 ORDER BY work_date, id",
                )?,
                (None, true) => self.conn.prepare(
                    "SELECT id FROM time_entries WHERE invoice_id IS NULL ORDER BY work_date, id",
                )?,
                (None, false) => self.conn.prepare(
                    "SELECT id FROM time_entries ORDER BY work_date, id",
                )?,
            };
            match (profile_id, unbilled_only) {
                (Some(pid), _) => stmt
                    .query_map(params![pid], |row| row.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?,
                (None, _) => stmt
                    .query_map([], |row| row.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?,
            }
        };
        ids.iter().map(|id| self.get_time_entry(*id)).collect()
    }

    pub fn update_time_entry(&self, entry_id: i64, entry: &TimeEntry) -> DbResult<TimeEntry> {
        let existing = self.get_time_entry(entry_id)?;
        if existing.invoice_id.is_some() {
            return Err(DbError::Business(
                "apontamento já faturado não pode ser alterado".into(),
            ));
        }
        entry.validate()?;
        if let Some(fav) = entry.favorecido_id {
            self.get_favorecido(fav)?;
        }
        self.conn.execute(
            "UPDATE time_entries SET description = ?1, work_date = ?2, hours = ?3, hourly_rate = ?4,
             favorecido_id = ?5, cost_center_id = ?6 WHERE id = ?7",
            params![
                norm(&entry.description),
                entry.work_date.to_string(),
                format_qty_milli(entry.hours_milli),
                entry.hourly_rate,
                entry.favorecido_id,
                entry.cost_center_id,
                entry_id,
            ],
        )?;
        self.get_time_entry(entry_id)
    }

    pub fn delete_time_entry(&self, entry_id: i64) -> DbResult<()> {
        let existing = self.get_time_entry(entry_id)?;
        if existing.invoice_id.is_some() {
            return Err(DbError::Business(
                "apontamento já faturado não pode ser excluído".into(),
            ));
        }
        self.conn
            .execute("DELETE FROM time_entries WHERE id = ?1", params![entry_id])?;
        Ok(())
    }

    fn resolve_invoice_items(
        &self,
        specs: &[InvoiceItemSpec],
        favorecido_id: Option<i64>,
    ) -> DbResult<Vec<InvoiceItem>> {
        let mut items = Vec::new();
        for spec in specs {
            let qty_milli = match &spec.qty {
                Some(text) => parse_qty_milli(text).map_err(DbError::Business)?,
                None => 1000,
            };
            if let Some(catalog_id) = spec.catalog_item_id {
                let catalog = self.get_catalog_item(catalog_id)?;
                items.push(InvoiceItem {
                    id: None,
                    description: norm(spec.description.as_deref().unwrap_or(&catalog.name)),
                    qty_milli,
                    unit_price: spec.unit_price.unwrap_or(catalog.unit_price),
                    kind: catalog.kind.clone(),
                    catalog_item_id: Some(catalog.id),
                    time_entry_id: None,
                    tax_code: if spec.tax_code.trim().is_empty() {
                        catalog.tax_code.clone()
                    } else {
                        norm(&spec.tax_code)
                    },
                    cnae_code: fiscal_pick(&spec.cnae_code, &catalog.cnae_code, true),
                    service_code: fiscal_pick(&spec.service_code, &catalog.service_code, false),
                    lc116_item: fiscal_pick(&spec.lc116_item, &catalog.lc116_item, false),
                    nbs_code: fiscal_pick(&spec.nbs_code, &catalog.nbs_code, false),
                    iss_rate_bp: fiscal_pick_rate(spec.iss_rate_bp, catalog.iss_rate_bp),
                    ncm: fiscal_pick(&spec.ncm, &catalog.ncm, true),
                    cest: fiscal_pick(&spec.cest, &catalog.cest, true),
                    cfop: fiscal_pick(&spec.cfop, &catalog.cfop, true),
                    tax_regime_code: fiscal_pick(
                        &spec.tax_regime_code,
                        &catalog.tax_regime_code,
                        false,
                    ),
                    tax_origin: fiscal_pick(&spec.tax_origin, &catalog.tax_origin, false),
                    icms_rate_bp: fiscal_pick_rate(spec.icms_rate_bp, catalog.icms_rate_bp),
                    ipi_rate_bp: fiscal_pick_rate(spec.ipi_rate_bp, catalog.ipi_rate_bp),
                    pis_rate_bp: fiscal_pick_rate(spec.pis_rate_bp, catalog.pis_rate_bp),
                    cofins_rate_bp: fiscal_pick_rate(spec.cofins_rate_bp, catalog.cofins_rate_bp),
                    gtin: fiscal_pick(&spec.gtin, &catalog.gtin, true),
                    sku: fiscal_pick(&spec.sku, &catalog.sku, false),
                    iss_exigibility: fiscal_pick_exigibility(
                        spec.iss_exigibility.as_deref(),
                        &catalog.iss_exigibility,
                    ),
                    service_municipality_code: fiscal_pick(
                        &spec.service_municipality_code,
                        &catalog.service_municipality_code,
                        true,
                    ),
                    pis_cst: fiscal_pick(&spec.pis_cst, &catalog.pis_cst, true),
                    cofins_cst: fiscal_pick(&spec.cofins_cst, &catalog.cofins_cst, true),
                    c_class_trib: fiscal_pick(&spec.c_class_trib, &catalog.c_class_trib, true),
                    ibs_rate_bp: fiscal_pick_rate(spec.ibs_rate_bp, catalog.ibs_rate_bp),
                    cbs_rate_bp: fiscal_pick_rate(spec.cbs_rate_bp, catalog.cbs_rate_bp),
                    cst_ibs_cbs: fiscal_pick(&spec.cst_ibs_cbs, &catalog.cst_ibs_cbs, true),
                    ibs_uf_rate_bp: fiscal_pick_rate(spec.ibs_uf_rate_bp, catalog.ibs_uf_rate_bp),
                    ibs_mun_rate_bp: fiscal_pick_rate(
                        spec.ibs_mun_rate_bp,
                        catalog.ibs_mun_rate_bp,
                    ),
                    ibs_cbs_bc_reduction_bp: fiscal_pick_rate(
                        spec.ibs_cbs_bc_reduction_bp,
                        catalog.ibs_cbs_bc_reduction_bp,
                    ),
                    ibs_cbs_aliquot_reduction_bp: fiscal_pick_rate(
                        spec.ibs_cbs_aliquot_reduction_bp,
                        catalog.ibs_cbs_aliquot_reduction_bp,
                    ),
                    ibs_cbs_presumed_credit_code: fiscal_pick(
                        &spec.ibs_cbs_presumed_credit_code,
                        &catalog.ibs_cbs_presumed_credit_code,
                        true,
                    ),
                    ibs_cbs_presumed_credit_bp: fiscal_pick_rate(
                        spec.ibs_cbs_presumed_credit_bp,
                        catalog.ibs_cbs_presumed_credit_bp,
                    ),
                });
            } else if let Some(entry_id) = spec.time_entry_id {
                let entry = self.get_time_entry(entry_id)?;
                if entry.invoice_id.is_some() {
                    return Err(DbError::Business("apontamento de horas já faturado".into()));
                }
                if let (Some(entry_fav), Some(invoice_fav)) = (entry.favorecido_id, favorecido_id) {
                    if entry_fav != invoice_fav {
                        return Err(DbError::Business(
                            "apontamento pertence a outro cliente".into(),
                        ));
                    }
                }
                items.push(InvoiceItem {
                    id: None,
                    description: norm(spec.description.as_deref().unwrap_or(&entry.description)),
                    qty_milli: entry.hours_milli,
                    unit_price: entry.hourly_rate,
                    kind: "time".to_string(),
                    catalog_item_id: None,
                    time_entry_id: Some(entry_id),
                    tax_code: String::new(),
                    cnae_code: fiscal_spec(&spec.cnae_code, true),
                    service_code: fiscal_spec(&spec.service_code, false),
                    lc116_item: fiscal_spec(&spec.lc116_item, false),
                    nbs_code: fiscal_spec(&spec.nbs_code, false),
                    iss_rate_bp: fiscal_spec_rate(spec.iss_rate_bp),
                    ncm: fiscal_spec(&spec.ncm, true),
                    cest: fiscal_spec(&spec.cest, true),
                    cfop: fiscal_spec(&spec.cfop, true),
                    tax_regime_code: fiscal_spec(&spec.tax_regime_code, false),
                    tax_origin: fiscal_spec_origin(&spec.tax_origin),
                    icms_rate_bp: fiscal_spec_rate(spec.icms_rate_bp),
                    ipi_rate_bp: fiscal_spec_rate(spec.ipi_rate_bp),
                    pis_rate_bp: fiscal_spec_rate(spec.pis_rate_bp),
                    cofins_rate_bp: fiscal_spec_rate(spec.cofins_rate_bp),
                    gtin: fiscal_spec(&spec.gtin, true),
                    sku: fiscal_spec(&spec.sku, false),
                    iss_exigibility: fiscal_spec_exigibility(&spec.iss_exigibility),
                    service_municipality_code: fiscal_spec(&spec.service_municipality_code, true),
                    pis_cst: fiscal_spec(&spec.pis_cst, true),
                    cofins_cst: fiscal_spec(&spec.cofins_cst, true),
                    c_class_trib: fiscal_spec(&spec.c_class_trib, true),
                    ibs_rate_bp: fiscal_spec_rate(spec.ibs_rate_bp),
                    cbs_rate_bp: fiscal_spec_rate(spec.cbs_rate_bp),
                    cst_ibs_cbs: fiscal_spec(&spec.cst_ibs_cbs, true),
                    ibs_uf_rate_bp: fiscal_spec_rate(spec.ibs_uf_rate_bp),
                    ibs_mun_rate_bp: fiscal_spec_rate(spec.ibs_mun_rate_bp),
                    ibs_cbs_bc_reduction_bp: fiscal_spec_rate(spec.ibs_cbs_bc_reduction_bp),
                    ibs_cbs_aliquot_reduction_bp: fiscal_spec_rate(
                        spec.ibs_cbs_aliquot_reduction_bp,
                    ),
                    ibs_cbs_presumed_credit_code: fiscal_spec(
                        &spec.ibs_cbs_presumed_credit_code,
                        true,
                    ),
                    ibs_cbs_presumed_credit_bp: fiscal_spec_rate(spec.ibs_cbs_presumed_credit_bp),
                });
            } else {
                items.push(InvoiceItem {
                    id: None,
                    description: norm(spec.description.as_deref().unwrap_or("")),
                    qty_milli,
                    unit_price: spec.unit_price.unwrap_or(0),
                    kind: spec.kind.clone().unwrap_or_else(|| "custom".to_string()),
                    catalog_item_id: None,
                    time_entry_id: None,
                    tax_code: norm(&spec.tax_code),
                    cnae_code: fiscal_spec(&spec.cnae_code, true),
                    service_code: fiscal_spec(&spec.service_code, false),
                    lc116_item: fiscal_spec(&spec.lc116_item, false),
                    nbs_code: fiscal_spec(&spec.nbs_code, false),
                    iss_rate_bp: fiscal_spec_rate(spec.iss_rate_bp),
                    ncm: fiscal_spec(&spec.ncm, true),
                    cest: fiscal_spec(&spec.cest, true),
                    cfop: fiscal_spec(&spec.cfop, true),
                    tax_regime_code: fiscal_spec(&spec.tax_regime_code, false),
                    tax_origin: fiscal_spec_origin(&spec.tax_origin),
                    icms_rate_bp: fiscal_spec_rate(spec.icms_rate_bp),
                    ipi_rate_bp: fiscal_spec_rate(spec.ipi_rate_bp),
                    pis_rate_bp: fiscal_spec_rate(spec.pis_rate_bp),
                    cofins_rate_bp: fiscal_spec_rate(spec.cofins_rate_bp),
                    gtin: fiscal_spec(&spec.gtin, true),
                    sku: fiscal_spec(&spec.sku, false),
                    iss_exigibility: fiscal_spec_exigibility(&spec.iss_exigibility),
                    service_municipality_code: fiscal_spec(&spec.service_municipality_code, true),
                    pis_cst: fiscal_spec(&spec.pis_cst, true),
                    cofins_cst: fiscal_spec(&spec.cofins_cst, true),
                    c_class_trib: fiscal_spec(&spec.c_class_trib, true),
                    ibs_rate_bp: fiscal_spec_rate(spec.ibs_rate_bp),
                    cbs_rate_bp: fiscal_spec_rate(spec.cbs_rate_bp),
                    cst_ibs_cbs: fiscal_spec(&spec.cst_ibs_cbs, true),
                    ibs_uf_rate_bp: fiscal_spec_rate(spec.ibs_uf_rate_bp),
                    ibs_mun_rate_bp: fiscal_spec_rate(spec.ibs_mun_rate_bp),
                    ibs_cbs_bc_reduction_bp: fiscal_spec_rate(spec.ibs_cbs_bc_reduction_bp),
                    ibs_cbs_aliquot_reduction_bp: fiscal_spec_rate(
                        spec.ibs_cbs_aliquot_reduction_bp,
                    ),
                    ibs_cbs_presumed_credit_code: fiscal_spec(
                        &spec.ibs_cbs_presumed_credit_code,
                        true,
                    ),
                    ibs_cbs_presumed_credit_bp: fiscal_spec_rate(spec.ibs_cbs_presumed_credit_bp),
                });
            }
        }
        Ok(items)
    }

    pub fn create_invoice(
        &mut self,
        profile_id: Option<i64>,
        header: &InvoiceHeader,
        specs: &[InvoiceItemSpec],
    ) -> DbResult<InvoiceRow> {
        let favorecido_id = header.favorecido_id;
        let account_id = header.account_id;
        let category_id = header.category_id;
        let cost_center_id = header.cost_center_id;
        let issue_date = &header.issue_date;
        let due_date = &header.due_date;
        let discount_amount = header.discount_amount;
        if let Some(fav) = favorecido_id {
            self.get_favorecido(fav)?;
        }
        if let Some(acc) = account_id {
            self.get_account(acc)?;
        }
        if let Some(cat) = category_id {
            self.get_category(cat)?;
        }
        if !["invoice", "quote"].contains(&header.doc_kind.as_str()) {
            return Err(DbError::Business(format!(
                "tipo de documento invalido: {}",
                header.doc_kind
            )));
        }
        let items = self.resolve_invoice_items(specs, favorecido_id)?;
        let invoice = Invoice {
            id: None,
            favorecido_id,
            issue_date: issue_date.to_string(),
            due_date: due_date.to_string(),
            status: "draft".to_string(),
            account_id,
            category_id,
            cost_center_id,
            notes: norm(&header.notes),
            pix_key: header.pix_key.trim().to_string(),
            discount_amount,
            items,
        };
        invoice.validate()?;
        if discount_amount > invoice.subtotal_amount() {
            return Err(DbError::Business("desconto maior que o subtotal".into()));
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO invoices (profile_id, favorecido_id, issue_date, due_date, status, account_id, category_id, cost_center_id, notes, pix_key, discount_amount, doc_kind)
             VALUES (?1, ?2, ?3, ?4, 'draft', ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                profile_id, favorecido_id, issue_date, due_date, account_id, category_id,
                cost_center_id, invoice.notes, invoice.pix_key, discount_amount, header.doc_kind,
            ],
        )?;
        let invoice_id = tx.last_insert_rowid();
        for item in &invoice.items {
            tx.execute(
                "INSERT INTO invoice_items (invoice_id, catalog_item_id, time_entry_id, description, kind, qty, unit_price, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38)",
                params![
                    invoice_id,
                    item.catalog_item_id,
                    item.time_entry_id,
                    item.description,
                    item.kind,
                    format_qty_milli(item.qty_milli),
                    item.unit_price,
                    item.tax_code,
                    item.cnae_code,
                    item.service_code,
                    item.lc116_item,
                    item.nbs_code,
                    item.iss_rate_bp,
                    item.ncm,
                    item.cest,
                    item.cfop,
                    item.tax_regime_code,
                    item.tax_origin,
                    item.icms_rate_bp,
                    item.ipi_rate_bp,
                    item.pis_rate_bp,
                    item.cofins_rate_bp,
                    item.gtin,
                    item.sku,
                    item.iss_exigibility,
                    item.service_municipality_code,
                    item.pis_cst,
                    item.cofins_cst,
                    item.c_class_trib,
                    item.ibs_rate_bp,
                    item.cbs_rate_bp,
                    item.cst_ibs_cbs,
                    item.ibs_uf_rate_bp,
                    item.ibs_mun_rate_bp,
                    item.ibs_cbs_bc_reduction_bp,
                    item.ibs_cbs_aliquot_reduction_bp,
                    item.ibs_cbs_presumed_credit_code,
                    item.ibs_cbs_presumed_credit_bp,
                ],
            )?;
        }
        tx.commit()?;
        for item in &invoice.items {
            if let Some(entry_id) = item.time_entry_id {
                self.conn.execute(
                    "UPDATE time_entries SET invoice_id = ?1 WHERE id = ?2",
                    params![invoice_id, entry_id],
                )?;
            }
        }
        self.get_invoice(invoice_id)
    }

    pub fn get_invoice(&self, invoice_id: i64) -> DbResult<InvoiceRow> {
        let base = self.conn.query_row(
            "SELECT id, profile_id, favorecido_id, issue_date, due_date, status, account_id, category_id, cost_center_id, notes, pix_key, discount_amount, doc_kind
             FROM invoices WHERE id = ?1",
            params![invoice_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<i64>>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, String>(10)?,
                    row.get::<_, i64>(11)?,
                    row.get::<_, String>(12)?,
                ))
            },
        ).optional()?
        .ok_or_else(|| DbError::NotFound(format!("fatura {invoice_id} não encontrada")))?;
        let items: Vec<InvoiceItem> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, catalog_item_id, time_entry_id, description, kind, qty, unit_price, tax_code, cnae_code, service_code, lc116_item, nbs_code, iss_rate_bp, ncm, cest, cfop, tax_regime_code, tax_origin, icms_rate_bp, ipi_rate_bp, pis_rate_bp, cofins_rate_bp, gtin, sku, iss_exigibility, service_municipality_code, pis_cst, cofins_cst, c_class_trib, ibs_rate_bp, cbs_rate_bp, cst_ibs_cbs, ibs_uf_rate_bp, ibs_mun_rate_bp, ibs_cbs_bc_reduction_bp, ibs_cbs_aliquot_reduction_bp, ibs_cbs_presumed_credit_code, ibs_cbs_presumed_credit_bp
                 FROM invoice_items WHERE invoice_id = ?1 ORDER BY id",
            )?;
            let rows = stmt.query_map(params![invoice_id], |row| {
                let qty_text: String = row.get(5)?;
                Ok(InvoiceItem {
                    id: Some(row.get(0)?),
                    catalog_item_id: row.get(1)?,
                    time_entry_id: row.get(2)?,
                    description: row.get(3)?,
                    kind: row.get(4)?,
                    qty_milli: parse_qty_milli(&qty_text).unwrap_or(1000),
                    unit_price: row.get(6)?,
                    tax_code: row.get(7)?,
                    cnae_code: row.get(8)?,
                    service_code: row.get(9)?,
                    lc116_item: row.get(10)?,
                    nbs_code: row.get(11)?,
                    iss_rate_bp: row.get(12)?,
                    ncm: row.get(13)?,
                    cest: row.get(14)?,
                    cfop: row.get(15)?,
                    tax_regime_code: row.get(16)?,
                    tax_origin: row.get(17)?,
                    icms_rate_bp: row.get(18)?,
                    ipi_rate_bp: row.get(19)?,
                    pis_rate_bp: row.get(20)?,
                    cofins_rate_bp: row.get(21)?,
                    gtin: row.get(22)?,
                    sku: row.get(23)?,
                    iss_exigibility: row.get(24)?,
                    service_municipality_code: row.get(25)?,
                    pis_cst: row.get(26)?,
                    cofins_cst: row.get(27)?,
                    c_class_trib: row.get(28)?,
                    ibs_rate_bp: row.get(29)?,
                    cbs_rate_bp: row.get(30)?,
                    cst_ibs_cbs: row.get(31)?,
                    ibs_uf_rate_bp: row.get(32)?,
                    ibs_mun_rate_bp: row.get(33)?,
                    ibs_cbs_bc_reduction_bp: row.get(34)?,
                    ibs_cbs_aliquot_reduction_bp: row.get(35)?,
                    ibs_cbs_presumed_credit_code: row.get(36)?,
                    ibs_cbs_presumed_credit_bp: row.get(37)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let invoice = Invoice {
            id: Some(base.0),
            favorecido_id: base.2,
            issue_date: base.3,
            due_date: base.4,
            status: base.5.clone(),
            account_id: base.6,
            category_id: base.7,
            cost_center_id: base.8,
            notes: base.9,
            pix_key: base.10,
            discount_amount: base.11,
            items,
        };
        let title = self.invoice_title(invoice_id)?;
        let title_status = title.as_ref().map(|t| t.status.clone());
        let effective = if invoice.status == "cancelled" {
            "cancelled".to_string()
        } else if let (Some(_), Some(status)) = (&title, &title_status) {
            match status.as_str() {
                "paid" => "paid".to_string(),
                "partial" => "partial".to_string(),
                "cancelled" => "cancelled".to_string(),
                _ => "open".to_string(),
            }
        } else {
            invoice.status.clone()
        };
        let subtotal_amount = invoice.subtotal_amount();
        let total_amount = invoice.total_amount();
        Ok(InvoiceRow {
            id: invoice.id.unwrap_or(invoice_id),
            profile_id: base.1,
            favorecido_id: invoice.favorecido_id,
            issue_date: invoice.issue_date,
            due_date: invoice.due_date,
            status: effective,
            stored_status: invoice.status,
            doc_kind: base.12,
            account_id: invoice.account_id,
            category_id: invoice.category_id,
            cost_center_id: invoice.cost_center_id,
            notes: invoice.notes,
            pix_key: invoice.pix_key,
            discount_amount: invoice.discount_amount,
            subtotal_amount,
            total_amount,
            title_id: title.map(|t| t.id),
            items: invoice.items,
        })
    }

    pub fn invoice_title(&self, invoice_id: i64) -> DbResult<Option<TitleRow>> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM titles WHERE invoice_id = ?1 ORDER BY id LIMIT 1",
                params![invoice_id],
                |row| row.get(0),
            )
            .optional()?;
        match found {
            Some(id) => Ok(Some(self.get_title(id)?)),
            None => Ok(None),
        }
    }

    pub fn list_invoices(
        &self,
        profile_id: Option<i64>,
        favorecido_id: Option<i64>,
        doc_kind: Option<&str>,
    ) -> DbResult<Vec<InvoiceRow>> {
        let mut sql = String::from("SELECT id FROM invoices WHERE 1 = 1");
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(pid) = profile_id {
            sql.push_str(" AND profile_id = ?");
            args.push(rusqlite::types::Value::Integer(pid));
        }
        if let Some(fav) = favorecido_id {
            sql.push_str(" AND favorecido_id = ?");
            args.push(rusqlite::types::Value::Integer(fav));
        }
        if let Some(kind) = doc_kind {
            sql.push_str(" AND doc_kind = ?");
            args.push(rusqlite::types::Value::Text(kind.to_string()));
        }
        sql.push_str(" ORDER BY id DESC");
        let ids: Vec<i64> = {
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), |row| {
                row.get::<_, i64>(0)
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        ids.iter().map(|id| self.get_invoice(*id)).collect()
    }

    pub fn update_invoice_header(
        &self,
        invoice_id: i64,
        header: &InvoiceHeader,
    ) -> DbResult<InvoiceRow> {
        let favorecido_id = header.favorecido_id;
        let account_id = header.account_id;
        let category_id = header.category_id;
        let cost_center_id = header.cost_center_id;
        let issue_date = &header.issue_date;
        let due_date = &header.due_date;
        let discount_amount = header.discount_amount;
        let current = self.get_invoice(invoice_id)?;
        if current.stored_status != "draft" {
            return Err(DbError::Business(
                "só é possível alterar uma fatura em rascunho".into(),
            ));
        }
        if discount_amount > current.subtotal_amount {
            return Err(DbError::Business("desconto maior que o subtotal".into()));
        }
        if let Some(fav) = favorecido_id {
            self.get_favorecido(fav)?;
        }
        if let Some(acc) = account_id {
            self.get_account(acc)?;
        }
        if let Some(cat) = category_id {
            self.get_category(cat)?;
        }
        self.conn.execute(
            "UPDATE invoices SET favorecido_id = ?1, issue_date = ?2, due_date = ?3, account_id = ?4,
             category_id = ?5, cost_center_id = ?6, notes = ?7, pix_key = ?8, discount_amount = ?9 WHERE id = ?10",
            params![
                favorecido_id, issue_date, due_date, account_id, category_id, cost_center_id,
                norm(&header.notes), header.pix_key.trim(), discount_amount, invoice_id,
            ],
        )?;
        self.get_invoice(invoice_id)
    }

    fn adjust_invoice_stock(&self, invoice: &InvoiceRow, sign: i64) -> DbResult<()> {
        for item in &invoice.items {
            if item.kind == "product" {
                if let Some(catalog_id) = item.catalog_item_id {
                    self.adjust_catalog_stock(catalog_id, sign * item.qty_milli)?;
                }
            }
        }
        Ok(())
    }

    fn unlink_invoice_time_entries(&self, invoice: &InvoiceRow) -> DbResult<()> {
        for item in &invoice.items {
            if let Some(entry_id) = item.time_entry_id {
                self.conn.execute(
                    "UPDATE time_entries SET invoice_id = NULL WHERE id = ?1",
                    params![entry_id],
                )?;
            }
        }
        Ok(())
    }

    pub fn emit_invoice(&mut self, invoice_id: i64) -> DbResult<InvoiceRow> {
        let invoice = self.get_invoice(invoice_id)?;
        if invoice.stored_status != "draft" {
            return Err(DbError::Business(
                "só é possível emitir uma fatura em rascunho".into(),
            ));
        }
        let Some(favorecido_id) = invoice.favorecido_id else {
            return Err(DbError::Business("informe o cliente da fatura".into()));
        };
        if invoice.doc_kind == "quote" {
            return Err(DbError::Business(
                "orcamento precisa ser aprovado antes de emitir a fatura".into(),
            ));
        }
        if invoice.items.is_empty() {
            return Err(DbError::Business(
                "a fatura precisa de pelo menos um item".into(),
            ));
        }
        if invoice.total_amount <= 0 {
            return Err(DbError::Business(
                "o total da fatura deve ser positivo".into(),
            ));
        }
        if invoice.issue_date.is_empty() || invoice.due_date.is_empty() {
            return Err(DbError::Business("informe emissão e vencimento".into()));
        }
        if invoice.due_date < invoice.issue_date {
            return Err(DbError::Business("vencimento anterior à emissão".into()));
        }
        let favorecido = self.get_favorecido(favorecido_id)?;
        let due = IsoDate::parse(&invoice.due_date).map_err(DbError::Core)?;
        self.create_title(
            invoice.profile_id,
            &Title {
                id: None,
                title_type: TitleType::Receivable,
                description: norm(&format!("Fatura #{invoice_id} — {}", favorecido.name)),
                amount: invoice.total_amount,
                due_date: due,
                status: TitleStatus::Open,
                account_id: invoice.account_id,
                category_id: invoice.category_id,
                cost_center_id: invoice.cost_center_id,
                notes: invoice.notes.clone(),
                paid_date: String::new(),
                paid_amount: 0,
                favorecido: favorecido.name.clone(),
                favorecido_id: Some(favorecido_id),
                invoice_id: Some(invoice_id),
                card_invoice_id: None,
                installment_no: 1,
                installment_total: 1,
                recurrence_id: String::new(),
                recurrence_kind: String::new(),
                recurrence_interval: String::new(),
                updated_at: String::new(),
            },
        )?;
        self.adjust_invoice_stock(&invoice, -1)?;
        self.conn.execute(
            "UPDATE invoices SET status = 'open' WHERE id = ?1",
            params![invoice_id],
        )?;
        self.get_invoice(invoice_id)
    }

    pub fn cancel_invoice(&mut self, invoice_id: i64) -> DbResult<InvoiceRow> {
        let invoice = self.get_invoice(invoice_id)?;
        if invoice.status == "cancelled" {
            return Err(DbError::Business("a fatura já está cancelada".into()));
        }
        let title = self.invoice_title(invoice_id)?;
        if invoice.stored_status == "draft" && title.is_none() {
            self.unlink_invoice_time_entries(&invoice)?;
            self.conn.execute(
                "UPDATE invoices SET status = 'cancelled' WHERE id = ?1",
                params![invoice_id],
            )?;
            return self.get_invoice(invoice_id);
        }
        if invoice.status != "open" || title.is_none() {
            return Err(DbError::Business(
                "só é possível cancelar fatura aberta ou em rascunho".into(),
            ));
        }
        let title = title.unwrap();
        if title.paid_amount > 0 {
            return Err(DbError::Business(
                "fatura com pagamento parcial não pode ser cancelada".into(),
            ));
        }
        self.update_title(
            title.id,
            &Title {
                id: Some(title.id),
                title_type: TitleType::parse(&title.title_type)?,
                description: title.description.clone(),
                amount: title.amount,
                due_date: IsoDate::parse(&title.due_date).map_err(DbError::Core)?,
                status: TitleStatus::Cancelled,
                account_id: title.account_id,
                category_id: title.category_id,
                cost_center_id: title.cost_center_id,
                notes: title.notes.clone(),
                paid_date: title.paid_date.clone(),
                paid_amount: title.paid_amount,
                favorecido: title.favorecido.clone(),
                favorecido_id: title.favorecido_id,
                invoice_id: title.invoice_id,
                card_invoice_id: title.card_invoice_id,
                installment_no: title.installment_no,
                installment_total: title.installment_total,
                recurrence_id: title.recurrence_id.clone(),
                recurrence_kind: title.recurrence_kind.clone(),
                recurrence_interval: title.recurrence_interval.clone(),
                updated_at: String::new(),
            },
        )?;
        self.adjust_invoice_stock(&invoice, 1)?;
        self.unlink_invoice_time_entries(&invoice)?;
        self.conn.execute(
            "UPDATE invoices SET status = 'cancelled' WHERE id = ?1",
            params![invoice_id],
        )?;
        self.get_invoice(invoice_id)
    }

    pub fn delete_invoice(&mut self, invoice_id: i64) -> DbResult<()> {
        let invoice = self.get_invoice(invoice_id)?;
        if invoice.stored_status != "draft" || self.invoice_title(invoice_id)?.is_some() {
            return Err(DbError::Business(
                "só é possível excluir fatura em rascunho".into(),
            ));
        }
        self.unlink_invoice_time_entries(&invoice)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM invoice_items WHERE invoice_id = ?1",
            params![invoice_id],
        )?;
        tx.execute("DELETE FROM invoices WHERE id = ?1", params![invoice_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Aprova um orçamento: converte em fatura emitida (baixa de estoque e
    /// título a receber). Orçamento pendente não move estoque nem gera título.
    pub fn approve_quote(&mut self, quote_id: i64) -> DbResult<InvoiceRow> {
        let invoice = self.get_invoice(quote_id)?;
        if invoice.doc_kind != "quote" {
            return Err(DbError::Business(
                "documento nao e um orcamento".to_string(),
            ));
        }
        if invoice.stored_status != "draft" {
            return Err(DbError::Business(
                "orcamento ja aprovado ou cancelado".to_string(),
            ));
        }
        // Mesmas conferencias da emissao, antes de virar fatura.
        if invoice.favorecido_id.is_none() {
            return Err(DbError::Business("informe o cliente da fatura".into()));
        }
        if invoice.items.is_empty() {
            return Err(DbError::Business(
                "a fatura precisa de pelo menos um item".into(),
            ));
        }
        if invoice.total_amount <= 0 {
            return Err(DbError::Business(
                "o total da fatura deve ser positivo".into(),
            ));
        }
        if invoice.issue_date.is_empty() || invoice.due_date.is_empty() {
            return Err(DbError::Business("informe emissao e vencimento".into()));
        }
        if invoice.due_date < invoice.issue_date {
            return Err(DbError::Business("vencimento anterior a emissao".into()));
        }
        self.conn.execute(
            "UPDATE invoices SET doc_kind = 'invoice' WHERE id = ?1",
            params![quote_id],
        )?;
        self.emit_invoice(quote_id)
    }

    /// Cancela um orçamento pendente (sem baixa de estoque/título).
    pub fn cancel_quote(&mut self, quote_id: i64) -> DbResult<InvoiceRow> {
        let invoice = self.get_invoice(quote_id)?;
        if invoice.doc_kind != "quote" {
            return Err(DbError::Business(
                "documento nao e um orcamento".to_string(),
            ));
        }
        if invoice.stored_status != "draft" {
            return Err(DbError::Business(
                "so e possivel cancelar orcamento pendente".into(),
            ));
        }
        self.cancel_invoice(quote_id)
    }

    pub fn pix_payload_for_invoice(&self, invoice_id: i64) -> DbResult<Option<String>> {
        let invoice = self.get_invoice(invoice_id)?;
        if invoice.pix_key.trim().is_empty() || invoice.total_amount <= 0 {
            return Ok(None);
        }
        let mut receiver_name = String::new();
        if let Some(pid) = invoice.profile_id {
            if let Ok(profile) = self.get_profile(pid) {
                receiver_name = if !profile.trade_name.trim().is_empty() {
                    profile.trade_name.clone()
                } else if !profile.legal_name.trim().is_empty() {
                    profile.legal_name.clone()
                } else {
                    profile.name.clone()
                };
            }
        }
        Ok(Some(money_core::build_pix_payload(
            &invoice.pix_key,
            invoice.total_amount,
            &format!("FATURA{invoice_id}"),
            &receiver_name,
            "",
        )?))
    }

    pub fn customer_statement(
        &self,
        profile_id: Option<i64>,
        favorecido_id: i64,
    ) -> DbResult<CustomerStatement> {
        let favorecido = self.get_favorecido(favorecido_id)?;
        let today = Local::now().format("%Y-%m-%d").to_string();
        let titles: Vec<TitleRow> = self
            .list_titles(profile_id, None)?
            .into_iter()
            .filter(|t| {
                t.favorecido_id == Some(favorecido_id)
                    && (t.status == "open" || t.status == "partial")
            })
            .collect();
        let invoices = self.list_invoices(profile_id, Some(favorecido_id), None)?;
        let remaining = |t: &TitleRow| (t.amount - t.paid_amount.max(0)).max(0);
        let totals = StatementTotals {
            receivable_open: titles
                .iter()
                .filter(|t| t.title_type == "receivable")
                .map(&remaining)
                .sum(),
            payable_open: titles
                .iter()
                .filter(|t| t.title_type == "payable")
                .map(&remaining)
                .sum(),
            overdue_receivable: titles
                .iter()
                .filter(|t| t.title_type == "receivable" && t.due_date < today)
                .map(&remaining)
                .sum(),
            overdue_payable: titles
                .iter()
                .filter(|t| t.title_type == "payable" && t.due_date < today)
                .map(&remaining)
                .sum(),
            open_count: titles.len() as i64,
        };
        Ok(CustomerStatement {
            favorecido,
            titles,
            invoices,
            totals,
        })
    }
}

type PdfLine = (Vec<(f32, String)>, u8, bool);

/// Monta um PDF A4 simples (Helvetica, texto em latin-1) a partir das
/// linhas dos relatórios. Sem compressão; xref calculado sobre os bytes.
fn build_reports_pdf(lines: &[PdfLine]) -> Vec<u8> {
    fn escape_into(out: &mut Vec<u8>, text: &str) {
        for ch in text.chars() {
            match ch {
                '\\' | '(' | ')' => {
                    out.push(b'\\');
                    out.push(ch as u8);
                }
                c if (c as u32) < 128 => out.push(c as u8),
                c if (c as u32) < 256 => out.push(c as u32 as u8),
                _ => out.push(b'?'),
            }
        }
    }

    let per_page = 42usize;
    let pages: Vec<&[PdfLine]> = if lines.is_empty() {
        vec![&[]]
    } else {
        lines.chunks(per_page).collect()
    };
    let page_count = pages.len();

    let mut objects: Vec<Vec<u8>> = Vec::new();
    // 1: Catalog, 2: Pages, 3: Helvetica, 4: Helvetica-Bold
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: Vec<String> = (0..page_count)
        .map(|i| format!("{} 0 R", 5 + i * 2))
        .collect();
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            page_count
        )
        .into_bytes(),
    );
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_vec());

    for (page_idx, page_lines) in pages.iter().enumerate() {
        let mut stream: Vec<u8> = Vec::new();
        let mut y = 792.0f32;
        for (segments, size, bold) in page_lines.iter() {
            if segments.is_empty() {
                y -= 16.0;
                continue;
            }
            for (x, text) in segments {
                stream.extend_from_slice(
                    format!(
                        "BT /F{} {} Tf 1 0 0 1 {} {} Tm (",
                        if *bold { 2 } else { 1 },
                        size,
                        *x as i32,
                        y as i32
                    )
                    .as_bytes(),
                );
                escape_into(&mut stream, text);
                stream.extend_from_slice(b") Tj ET\n");
            }
            y -= *size as f32 + 6.0;
        }
        stream.extend_from_slice(
            format!(
                "BT /F1 9 Tf 1 0 0 1 40 36 Tm (Pagina {} de {}) Tj ET\n",
                page_idx + 1,
                page_count
            )
            .as_bytes(),
        );
        let page_obj = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            6 + page_idx * 2
        );
        objects.push(page_obj.into_bytes());
        let mut content_obj = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        content_obj.extend_from_slice(&stream);
        content_obj.extend_from_slice(b"\nendstream");
        objects.push(content_obj);
    }

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets: Vec<usize> = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects.len() + 1,
            xref_pos
        )
        .as_bytes(),
    );
    out
}

fn map_profile(row: &Row<'_>) -> rusqlite::Result<ProfileRow> {
    Ok(ProfileRow {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        cnpj: row.get(3)?,
        legal_name: row.get(4)?,
        trade_name: row.get(5)?,
        opened_on: row.get(6)?,
        annual_limit: row.get(7)?,
        activity: row.get(8)?,
        active: row.get::<_, i64>(9)? != 0,
    })
}

fn map_account(row: &Row<'_>) -> rusqlite::Result<AccountRow> {
    Ok(AccountRow {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        name: row.get(2)?,
        account_type: row.get(3)?,
        initial_balance: row.get(4)?,
        active: row.get::<_, i64>(5)? != 0,
        credit_limit: row.get(6)?,
        closing_day: row.get(7)?,
        due_day: row.get(8)?,
        loan_monthly_rate: row.get(9)?,
        loan_min_payment: row.get(10)?,
    })
}

fn map_category(row: &Row<'_>) -> rusqlite::Result<CategoryRow> {
    Ok(CategoryRow {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        name: row.get(2)?,
        kind: row.get(3)?,
        parent_id: row.get(4)?,
    })
}

fn map_transaction(row: &Row<'_>, splits: &[Split]) -> rusqlite::Result<TransactionRow> {
    Ok(TransactionRow {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        date: row.get(2)?,
        description: row.get(3)?,
        account_id: row.get(4)?,
        amount: row.get(5)?,
        category_id: row.get(6)?,
        transfer_account_id: row.get(7)?,
        cost_center_id: row.get(8)?,
        splits: splits.to_vec(),
        notes: row.get(9)?,
        reconciled: row.get::<_, i64>(10)? != 0,
        doc_issued: row.get::<_, i64>(11)? != 0,
        title_id: row.get(12)?,
        external_id: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn map_favorecido(row: &Row<'_>) -> rusqlite::Result<FavorecidoRow> {
    Ok(FavorecidoRow {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        name: row.get(2)?,
        kind: row.get(3)?,
        document: row.get(4)?,
        phone: row.get(5)?,
        email: row.get(6)?,
        notes: row.get(7)?,
        active: row.get::<_, i64>(8)? != 0,
        payment_terms_days: row.get(9)?,
        credit_limit: row.get(10)?,
    })
}

/// Snapshot fiscal: valor da especificação prevalece quando informado;
/// caso contrário vale o dado do catálogo.
fn fiscal_pick(spec: &str, catalog: &str, digits: bool) -> String {
    if spec.trim().is_empty() {
        return catalog.to_string();
    }
    if digits {
        digits_only(spec)
    } else {
        spec.trim().to_uppercase()
    }
}

fn fiscal_pick_rate(spec: Option<i64>, catalog: i64) -> i64 {
    spec.unwrap_or(catalog)
}

fn fiscal_pick_exigibility(spec: Option<&str>, catalog: &str) -> String {
    match spec {
        Some(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => {
            if catalog.trim().is_empty() {
                "1".to_string()
            } else {
                catalog.trim().to_string()
            }
        }
    }
}

fn fiscal_spec(spec: &str, digits: bool) -> String {
    if digits {
        digits_only(spec)
    } else {
        spec.trim().to_uppercase()
    }
}

fn fiscal_spec_rate(spec: Option<i64>) -> i64 {
    spec.unwrap_or(0)
}

fn fiscal_spec_exigibility(spec: &Option<String>) -> String {
    match spec {
        Some(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => "1".to_string(),
    }
}

fn fiscal_spec_origin(spec: &str) -> String {
    if spec.trim().is_empty() {
        "0".to_string()
    } else {
        spec.trim().to_string()
    }
}

fn digits_only(value: &str) -> String {
    value.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn map_catalog_item(row: &Row<'_>) -> rusqlite::Result<CatalogItemRow> {
    let kind: String = row.get(3)?;
    let stock_qty: String = row.get(22)?;
    let min_stock: String = row.get(23)?;
    let low_stock = kind == "product"
        && parse_qty_milli(&stock_qty).unwrap_or(0) <= parse_qty_milli(&min_stock).unwrap_or(0);
    Ok(CatalogItemRow {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        name: row.get(2)?,
        kind,
        unit_price: row.get(4)?,
        unit: row.get(5)?,
        description: row.get(6)?,
        tax_code: row.get(7)?,
        cnae_code: row.get(8)?,
        service_code: row.get(9)?,
        lc116_item: row.get(10)?,
        nbs_code: row.get(11)?,
        iss_rate_bp: row.get(12)?,
        ncm: row.get(13)?,
        cest: row.get(14)?,
        cfop: row.get(15)?,
        tax_regime_code: row.get(16)?,
        tax_origin: row.get(17)?,
        icms_rate_bp: row.get(18)?,
        ipi_rate_bp: row.get(19)?,
        pis_rate_bp: row.get(20)?,
        cofins_rate_bp: row.get(21)?,
        stock_qty,
        min_stock,
        active: row.get::<_, i64>(24)? != 0,
        gtin: row.get(25)?,
        sku: row.get(26)?,
        iss_exigibility: row.get(27)?,
        service_municipality_code: row.get(28)?,
        pis_cst: row.get(29)?,
        cofins_cst: row.get(30)?,
        c_class_trib: row.get(31)?,
        ibs_rate_bp: row.get(32)?,
        cbs_rate_bp: row.get(33)?,
        cst_ibs_cbs: row.get(34)?,
        ibs_uf_rate_bp: row.get(35)?,
        ibs_mun_rate_bp: row.get(36)?,
        ibs_cbs_bc_reduction_bp: row.get(37)?,
        ibs_cbs_aliquot_reduction_bp: row.get(38)?,
        ibs_cbs_presumed_credit_code: row.get(39)?,
        ibs_cbs_presumed_credit_bp: row.get(40)?,
        low_stock,
    })
}

fn fiscal_pick_str(existing: &str, new: &str) -> String {
    if existing.is_empty() {
        new.to_string()
    } else {
        existing.to_string()
    }
}

fn fiscal_pick_rate0(existing: i64, new: i64) -> i64 {
    if existing == 0 {
        new
    } else {
        existing
    }
}

fn catalog_item_from_nfe(item: &NfeItem) -> CatalogItem {
    CatalogItem {
        id: None,
        name: item.description.clone(),
        kind: "product".to_string(),
        unit_price: item.unit_price,
        unit: if item.unit.trim().is_empty() {
            "UN".to_string()
        } else {
            item.unit.clone()
        },
        description: String::new(),
        tax_code: item.icms_cst.clone(),
        cnae_code: String::new(),
        service_code: String::new(),
        lc116_item: String::new(),
        nbs_code: String::new(),
        iss_rate_bp: 0,
        ncm: item.ncm.clone(),
        cest: item.cest.clone(),
        cfop: item.cfop.clone(),
        tax_regime_code: item.icms_cst.clone(),
        tax_origin: if item.icms_origin.trim().is_empty() {
            "0".to_string()
        } else {
            item.icms_origin.clone()
        },
        icms_rate_bp: item.icms_rate_bp,
        ipi_rate_bp: item.ipi_rate_bp,
        pis_rate_bp: item.pis_rate_bp,
        cofins_rate_bp: item.cofins_rate_bp,
        gtin: item.gtin.clone(),
        sku: item.code.clone(),
        iss_exigibility: "1".to_string(),
        service_municipality_code: String::new(),
        pis_cst: item.pis_cst.clone(),
        cofins_cst: item.cofins_cst.clone(),
        c_class_trib: item.c_class_trib.clone(),
        ibs_rate_bp: item.ibs_uf_rate_bp + item.ibs_mun_rate_bp,
        cbs_rate_bp: item.cbs_rate_bp,
        cst_ibs_cbs: item.cst_ibs_cbs.clone(),
        ibs_uf_rate_bp: item.ibs_uf_rate_bp,
        ibs_mun_rate_bp: item.ibs_mun_rate_bp,
        ibs_cbs_bc_reduction_bp: item.ibs_cbs_bc_reduction_bp,
        ibs_cbs_aliquot_reduction_bp: item.ibs_cbs_aliquot_reduction_bp,
        ibs_cbs_presumed_credit_code: String::new(),
        ibs_cbs_presumed_credit_bp: 0,
        stock_qty_milli: item.qty_milli,
        min_stock_milli: 0,
        active: true,
    }
}

fn catalog_item_merged(existing: &CatalogItemRow, item: &NfeItem) -> CatalogItem {
    let from_item = catalog_item_from_nfe(item);
    let current_stock = parse_qty_milli(&existing.stock_qty).unwrap_or(0);
    let min_stock = parse_qty_milli(&existing.min_stock).unwrap_or(0);
    CatalogItem {
        id: Some(existing.id),
        name: existing.name.clone(),
        kind: existing.kind.clone(),
        unit_price: if item.unit_price > 0 {
            item.unit_price
        } else {
            existing.unit_price
        },
        unit: existing.unit.clone(),
        description: existing.description.clone(),
        tax_code: fiscal_pick_str(&existing.tax_code, &from_item.tax_code),
        cnae_code: existing.cnae_code.clone(),
        service_code: existing.service_code.clone(),
        lc116_item: existing.lc116_item.clone(),
        nbs_code: existing.nbs_code.clone(),
        iss_rate_bp: existing.iss_rate_bp,
        ncm: fiscal_pick_str(&existing.ncm, &from_item.ncm),
        cest: fiscal_pick_str(&existing.cest, &from_item.cest),
        cfop: fiscal_pick_str(&existing.cfop, &from_item.cfop),
        tax_regime_code: fiscal_pick_str(&existing.tax_regime_code, &from_item.tax_regime_code),
        tax_origin: existing.tax_origin.clone(),
        icms_rate_bp: fiscal_pick_rate0(existing.icms_rate_bp, from_item.icms_rate_bp),
        ipi_rate_bp: fiscal_pick_rate0(existing.ipi_rate_bp, from_item.ipi_rate_bp),
        pis_rate_bp: fiscal_pick_rate0(existing.pis_rate_bp, from_item.pis_rate_bp),
        cofins_rate_bp: fiscal_pick_rate0(existing.cofins_rate_bp, from_item.cofins_rate_bp),
        gtin: fiscal_pick_str(&existing.gtin, &from_item.gtin),
        sku: fiscal_pick_str(&existing.sku, &from_item.sku),
        iss_exigibility: existing.iss_exigibility.clone(),
        service_municipality_code: existing.service_municipality_code.clone(),
        pis_cst: fiscal_pick_str(&existing.pis_cst, &from_item.pis_cst),
        cofins_cst: fiscal_pick_str(&existing.cofins_cst, &from_item.cofins_cst),
        c_class_trib: fiscal_pick_str(&existing.c_class_trib, &from_item.c_class_trib),
        ibs_rate_bp: fiscal_pick_rate0(existing.ibs_rate_bp, from_item.ibs_rate_bp),
        cbs_rate_bp: fiscal_pick_rate0(existing.cbs_rate_bp, from_item.cbs_rate_bp),
        cst_ibs_cbs: fiscal_pick_str(&existing.cst_ibs_cbs, &from_item.cst_ibs_cbs),
        ibs_uf_rate_bp: fiscal_pick_rate0(existing.ibs_uf_rate_bp, from_item.ibs_uf_rate_bp),
        ibs_mun_rate_bp: fiscal_pick_rate0(existing.ibs_mun_rate_bp, from_item.ibs_mun_rate_bp),
        ibs_cbs_bc_reduction_bp: fiscal_pick_rate0(
            existing.ibs_cbs_bc_reduction_bp,
            from_item.ibs_cbs_bc_reduction_bp,
        ),
        ibs_cbs_aliquot_reduction_bp: fiscal_pick_rate0(
            existing.ibs_cbs_aliquot_reduction_bp,
            from_item.ibs_cbs_aliquot_reduction_bp,
        ),
        ibs_cbs_presumed_credit_code: existing.ibs_cbs_presumed_credit_code.clone(),
        ibs_cbs_presumed_credit_bp: existing.ibs_cbs_presumed_credit_bp,
        stock_qty_milli: current_stock + item.qty_milli,
        min_stock_milli: min_stock,
        active: existing.active,
    }
}

fn map_title(row: &Row<'_>) -> rusqlite::Result<TitleRow> {
    Ok(TitleRow {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        title_type: row.get(2)?,
        description: row.get(3)?,
        amount: row.get(4)?,
        due_date: row.get(5)?,
        status: row.get(6)?,
        account_id: row.get(7)?,
        category_id: row.get(8)?,
        cost_center_id: row.get(9)?,
        notes: row.get(10)?,
        paid_date: row.get(11)?,
        paid_amount: row.get(12)?,
        favorecido: row.get(13)?,
        favorecido_id: row.get(14)?,
        invoice_id: row.get(15)?,
        updated_at: row.get(16)?,
        nfe_key: row.get(17)?,
        card_invoice_id: row.get(18)?,
        installment_no: row.get(19)?,
        installment_total: row.get(20)?,
        recurrence_id: row.get(21)?,
        recurrence_kind: row.get(22)?,
        recurrence_interval: row.get(23)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use money_core::{Account, AccountType};

    fn setup() -> (Db, i64, i64) {
        let mut db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Pessoal", "personal", 0).unwrap();
        let acc = db
            .create_account(
                Some(profile.id),
                &Account {
                    id: None,
                    name: "Banco".to_string(),
                    account_type: AccountType::Bank,
                    initial_balance: 100_000,
                    active: true,
                    credit_limit: 0,
                    closing_day: None,
                    due_day: None,
                    loan_monthly_rate: "0".to_string(),
                    loan_min_payment: 0,
                },
            )
            .unwrap();
        (db, profile.id, acc.id)
    }

    fn txn(account_id: i64, amount: i64, category_id: Option<i64>) -> Transaction {
        Transaction {
            id: None,
            date: IsoDate::parse("2026-12-01").unwrap(),
            account_id,
            amount,
            description: "teste".to_string(),
            category_id,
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
    fn profile_seeds_default_categories() {
        let (db, pid, _) = setup();
        let cats = db.list_categories(Some(pid), None).unwrap();
        assert_eq!(cats.len(), 12);
    }

    #[test]
    fn balances_respect_cutoff_and_transfers() {
        let (mut db, pid, acc_id) = setup();
        let other = db
            .create_account(
                Some(pid),
                &Account {
                    id: None,
                    name: "Poupança".to_string(),
                    account_type: AccountType::Savings,
                    initial_balance: 0,
                    active: true,
                    credit_limit: 0,
                    closing_day: None,
                    due_day: None,
                    loan_monthly_rate: "0".to_string(),
                    loan_min_payment: 0,
                },
            )
            .unwrap();
        db.create_transaction(Some(pid), &txn(acc_id, -30_000, None))
            .unwrap();
        let mut transfer = txn(acc_id, -20_000, None);
        transfer.transfer_account_id = Some(other.id);
        transfer.category_id = None;
        db.create_transaction(Some(pid), &transfer).unwrap();
        let mut future = txn(acc_id, 50_000, None);
        future.date = IsoDate::parse("2027-01-01").unwrap();
        db.create_transaction(Some(pid), &future).unwrap();

        let balances = db
            .account_balances(acc_id, Some(IsoDate::parse("2026-12-31").unwrap()))
            .unwrap();
        assert_eq!(balances.balance, 50_000);
        assert_eq!(balances.future, 50_000);
        let dest = db
            .account_balances(other.id, Some(IsoDate::parse("2026-12-31").unwrap()))
            .unwrap();
        assert_eq!(dest.balance, 20_000);
    }

    #[test]
    fn invalid_splits_roll_back() {
        let (mut db, pid, acc_id) = setup();
        let cats = db
            .list_categories(Some(pid), Some(CategoryKind::Expense))
            .unwrap();
        let mut bad = txn(acc_id, -10_000, None);
        bad.splits = vec![Split {
            category_id: cats[0].id,
            amount: -9_999,
            cost_center_id: None,
        }];
        assert!(db.create_transaction(Some(pid), &bad).is_err());
        assert_eq!(
            db.list_transactions(Some(pid), None, None, None)
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn settle_and_unsettle_title() {
        let (mut db, pid, acc_id) = setup();
        let title = db
            .create_title(
                Some(pid),
                &Title {
                    id: None,
                    title_type: TitleType::Receivable,
                    description: "Venda".to_string(),
                    amount: 29_000,
                    due_date: IsoDate::parse("2026-12-20").unwrap(),
                    status: TitleStatus::Open,
                    account_id: Some(acc_id),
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
                },
            )
            .unwrap();
        let payment = db
            .create_transaction(Some(pid), &txn(acc_id, 29_000, None))
            .unwrap();
        let (settled, linked) = db.settle_title(title.id, payment.id).unwrap();
        assert_eq!(settled.status, "paid");
        assert_eq!(settled.paid_amount, 29_000);
        assert!(linked.reconciled);

        let reopened = db.unsettle_transaction(payment.id).unwrap().unwrap();
        assert_eq!(reopened.status, "open");
        assert_eq!(reopened.paid_amount, 0);
        let unlinked = db.get_transaction(payment.id).unwrap();
        assert_eq!(unlinked.title_id, None);
        assert!(!unlinked.reconciled);
    }

    #[test]
    fn account_update_and_delete_guard() {
        let (mut db, pid, acc_id) = setup();
        let mut updated = money_core::Account {
            id: Some(acc_id),
            name: "Banco novo".to_string(),
            account_type: AccountType::Bank,
            initial_balance: 200_000,
            active: true,
            credit_limit: 0,
            closing_day: None,
            due_day: None,
            loan_monthly_rate: "0".to_string(),
            loan_min_payment: 0,
        };
        let row = db.update_account(acc_id, &updated).unwrap();
        assert_eq!(row.name, "BANCO NOVO");
        assert_eq!(row.initial_balance, 200_000);

        // Com lançamento, excluir é recusado (como no app atual).
        db.create_transaction(Some(pid), &txn(acc_id, -1_000, None))
            .unwrap();
        assert!(db.delete_account(acc_id).is_err());

        // Sem uso, exclui.
        updated.name = "Temp".to_string();
        let temp = db.create_account(Some(pid), &updated).unwrap();
        db.delete_account(temp.id).unwrap();
        assert!(db.get_account(temp.id).is_err());
    }

    #[test]
    fn category_and_transaction_updates() {
        let (mut db, pid, acc_id) = setup();
        let cats = db
            .list_categories(Some(pid), Some(CategoryKind::Expense))
            .unwrap();
        let first = &cats[0];
        let renamed = Category {
            id: Some(first.id),
            name: "Moradia e contas".to_string(),
            kind: CategoryKind::Expense,
            parent_id: None,
        };
        let row = db.update_category(first.id, &renamed).unwrap();
        assert_eq!(row.name, "MORADIA E CONTAS");

        let created = db
            .create_transaction(Some(pid), &txn(acc_id, -5_000, Some(first.id)))
            .unwrap();
        let mut edited = txn(acc_id, -6_500, Some(first.id));
        edited.description = "editado".to_string();
        let updated = db.update_transaction(created.id, &edited).unwrap();
        assert_eq!(updated.amount, -6_500);
        assert_eq!(updated.description, "EDITADO");
    }

    #[test]
    fn import_dedupes_and_suggests_category() {
        let (mut db, pid, acc_id) = setup();
        let cats = db
            .list_categories(Some(pid), Some(CategoryKind::Expense))
            .unwrap();
        let food = cats.iter().find(|c| c.name == "ALIMENTAÇÃO").unwrap().id;
        // Histórico: SUPERMERCADO sempre na ALIMENTAÇÃO.
        let mut history = txn(acc_id, -4_250, Some(food));
        history.description = "SUPERMERCADO".to_string();
        db.create_transaction(Some(pid), &history).unwrap();

        let item = ImportCommitItem {
            date: IsoDate::parse("2026-03-15").unwrap(),
            amount: -4_250,
            description: "SUPERMERCADO".to_string(),
            external_id: "ABC123".to_string(),
            category_id: None,
        };
        let first = db
            .import_transactions(Some(pid), acc_id, std::slice::from_ref(&item))
            .unwrap();
        assert_eq!(first.imported, 1);
        let imported = db
            .list_transactions(Some(pid), Some(acc_id), None, None)
            .unwrap();
        let row = imported.iter().find(|t| t.external_id == "ABC123").unwrap();
        assert_eq!(row.category_id, Some(food));
        assert_eq!(row.description, "SUPERMERCADO");

        // Reimportar (mesmo external_id) não duplica.
        let again = db.import_transactions(Some(pid), acc_id, &[item]).unwrap();
        assert_eq!(again.imported, 0);
        assert_eq!(again.skipped, 1);

        // Sem external_id, a chave (data/valor/descrição) também deduplica.
        let no_ext = ImportCommitItem {
            date: IsoDate::parse("2026-03-15").unwrap(),
            amount: -4_250,
            description: "SUPERMERCADO".to_string(),
            external_id: String::new(),
            category_id: None,
        };
        let third = db
            .import_transactions(Some(pid), acc_id, &[no_ext])
            .unwrap();
        assert_eq!(third.imported, 0);
        assert_eq!(third.skipped, 1);
    }

    #[test]
    fn backup_and_restore_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "money2026-backup-test-{}-{}",
            std::process::id(),
            Local::now().format("%Y%m%d%H%M%S")
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("money2026.sqlite");
        let mut db = Db::open(db_path.to_str().unwrap()).unwrap();
        let profile = db.create_profile("Pessoal", "personal", 0).unwrap();
        let acc = db
            .create_account(
                Some(profile.id),
                &Account {
                    id: None,
                    name: "Banco".to_string(),
                    account_type: AccountType::Bank,
                    initial_balance: 0,
                    active: true,
                    credit_limit: 0,
                    closing_day: None,
                    due_day: None,
                    loan_monthly_rate: "0".to_string(),
                    loan_min_payment: 0,
                },
            )
            .unwrap();
        let created = db
            .create_transaction(Some(profile.id), &txn(acc.id, -1_234, None))
            .unwrap();

        let backup = db.create_backup().unwrap();
        assert!(backup.size_bytes > 0);
        assert_eq!(db.list_backups().unwrap().len(), 1);

        db.delete_transaction(created.id).unwrap();
        assert_eq!(
            db.list_transactions(Some(profile.id), None, None, None)
                .unwrap()
                .len(),
            0
        );

        let pre = db.restore_backup(&backup.name).unwrap();
        assert!(pre.name.contains("pre-restore"));
        assert_eq!(
            db.list_transactions(Some(profile.id), None, None, None)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(db.list_backups().unwrap().len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconcile_session_flow_and_lock() {
        let (mut db, pid, acc_id) = setup(); // saldo inicial 100_000
        let t1 = db
            .create_transaction(Some(pid), &txn(acc_id, -10_000, None))
            .unwrap();
        let mut t2 = txn(acc_id, 50_000, None);
        t2.date = IsoDate::parse("2026-12-05").unwrap();
        let t2 = db.create_transaction(Some(pid), &t2).unwrap();
        let mut future = txn(acc_id, 9_999, None);
        future.date = IsoDate::parse("2027-01-01").unwrap();
        let future = db.create_transaction(Some(pid), &future).unwrap();

        let summary = db.reconciliation_summary(acc_id).unwrap();
        assert_eq!(summary.pending_count, 3);
        // Saldo até hoje exclui o lançamento futuro (2027).
        assert_eq!(summary.balance, 140_000);

        let session = db
            .create_reconcile_session(
                Some(pid),
                acc_id,
                IsoDate::parse("2026-12-31").unwrap(),
                140_000,
            )
            .unwrap();
        assert_eq!(session.pending_count_up_to, 2);
        assert_eq!(session.reconciled_total_up_to, 0);

        // Fechar com pendentes é recusado.
        assert!(db.close_reconcile_session(session.id).is_err());

        // Concilia só os selecionados primeiro.
        let after_one = db.reconcile_up_to(session.id, Some(&[t1.id])).unwrap();
        assert_eq!(after_one.pending_count_up_to, 1);
        assert_eq!(after_one.reconciled_total_up_to, -10_000);

        let done = db.reconcile_up_to(session.id, None).unwrap();
        assert_eq!(done.pending_count_up_to, 0);
        assert_eq!(done.reconciled_total_up_to, 40_000);
        // Espelha o Python: diferença = saldo do extrato − lançamentos conciliados.
        assert_eq!(done.difference, 140_000 - 40_000);

        let closed = db.close_reconcile_session(session.id).unwrap();
        assert_eq!(closed.status, "closed");
        // Lançamento de sessão fechada fica travado; o futuro segue livre.
        assert!(db.delete_transaction(t2.id).is_err());
        db.delete_transaction(future.id).unwrap();

        // Reabrir destrava e volta a aceitar.
        let reopened = db.reopen_reconcile_session(session.id).unwrap();
        assert_eq!(reopened.status, "open");
        db.set_reconciled(t1.id, false, None).unwrap();
        assert_eq!(
            db.session_summary(session.id).unwrap().pending_count_up_to,
            1
        );
    }

    #[test]
    fn mei_report_caderno_and_csv() {
        let mut db = Db::open_in_memory().unwrap();
        let profile = db
            .create_profile_full(&ProfileInput {
                name: "MEI Teste".to_string(),
                kind: "business".to_string(),
                cnpj: "12.345.678/0001-90".to_string(),
                legal_name: "MEI Teste LTDA".to_string(),
                trade_name: "Loja Teste".to_string(),
                opened_on: "2026-01-05".to_string(),
                annual_limit: 8_100_000,
                activities: vec!["servicos".to_string(), "comercio".to_string()],
            })
            .unwrap();
        assert_eq!(profile.cnpj, "12.345.678/0001-90");
        assert_eq!(profile.activity, "servicos,comercio");

        let acc = db
            .create_account(
                Some(profile.id),
                &Account {
                    id: None,
                    name: "Banco PJ".to_string(),
                    account_type: AccountType::Bank,
                    initial_balance: 0,
                    active: true,
                    credit_limit: 0,
                    closing_day: None,
                    due_day: None,
                    loan_monthly_rate: "0".to_string(),
                    loan_min_payment: 0,
                },
            )
            .unwrap();
        let cats: std::collections::HashMap<String, i64> = db
            .list_categories(Some(profile.id), None)
            .unwrap()
            .into_iter()
            .map(|cat| (cat.name, cat.id))
            .collect();
        let sale_doc = {
            let mut t = txn(acc.id, 500_000, Some(cats["SALÁRIO"]));
            t.date = IsoDate::parse("2026-12-05").unwrap();
            t.doc_issued = true;
            t
        };
        let sale_no_doc = {
            let mut t = txn(acc.id, 200_000, Some(cats["SALÁRIO"]));
            t.date = IsoDate::parse("2026-12-06").unwrap();
            t
        };
        let expense = {
            let mut t = txn(acc.id, -50_000, Some(cats["ALIMENTAÇÃO"]));
            t.date = IsoDate::parse("2026-12-07").unwrap();
            t
        };
        db.create_transaction(Some(profile.id), &sale_doc).unwrap();
        db.create_transaction(Some(profile.id), &sale_no_doc)
            .unwrap();
        db.create_transaction(Some(profile.id), &expense).unwrap();

        let report = db.mei_monthly_report(profile.id, 2026).unwrap();
        assert_eq!(report.revenue_total, 700_000);
        assert_eq!(report.expense_total, 50_000);
        assert_eq!(report.result_total, 650_000);
        assert_eq!(report.limit_used_pct, 8);
        assert!(!report.limit_exceeded);
        assert_eq!(report.months[11].revenue, 700_000);

        let caderno = db.mei_monthly_caderno(profile.id, 2026, 12).unwrap();
        assert_eq!(caderno.sales_with_doc, 500_000);
        assert_eq!(caderno.sales_without_doc, 200_000);
        assert_eq!(caderno.sales_total, 700_000);
        assert_eq!(caderno.profit, 650_000);
        let numbers: Vec<u32> = caderno.lines.iter().map(|line| line.number).collect();
        assert_eq!(numbers, vec![7, 8, 9, 1, 2, 3]);
        assert_eq!(caderno.lines[0].amount, 200_000);
        assert_eq!(caderno.lines[1].amount, 500_000);

        let csv = db.mei_export_csv(profile.id, 2026).unwrap();
        assert!(csv.contains("receita_faturamento;7.000,00"), "{csv}");
        assert!(csv.contains("limite_anual_mei;81.000,00"), "{csv}");
        assert!(csv.contains("despesas_por_categoria"), "{csv}");

        // Edição do perfil persiste CNPJ/atividade atualizados.
        let updated = db
            .update_profile(
                profile.id,
                &ProfileInput {
                    name: "MEI Teste".to_string(),
                    kind: "business".to_string(),
                    cnpj: "98.765.432/0001-10".to_string(),
                    activities: vec!["comercio".to_string()],
                    annual_limit: 8_100_000,
                    ..ProfileInput::default()
                },
            )
            .unwrap();
        assert_eq!(updated.cnpj, "98.765.432/0001-10");
        assert_eq!(updated.activity, "comercio");
    }

    #[test]
    fn delete_profile_guards() {
        let mut db = Db::open_in_memory().unwrap();
        let solo = db.create_profile("Solo", "personal", 0).unwrap();
        // Único perfil não pode ser excluído.
        assert!(db.delete_profile(solo.id).is_err());

        let extra = db.create_profile("Extra", "personal", 0).unwrap();
        // Sem dados (só categorias de seed), exclui e apaga as categorias.
        db.delete_profile(extra.id).unwrap();
        assert!(db.get_profile(extra.id).is_err());
        assert_eq!(db.list_categories(Some(extra.id), None).unwrap().len(), 0);

        // Com conta vinculada, recusa.
        let with_data = db.create_profile("Com dados", "personal", 0).unwrap();
        db.create_account(
            Some(with_data.id),
            &Account {
                id: None,
                name: "Banco".to_string(),
                account_type: AccountType::Bank,
                initial_balance: 0,
                active: true,
                credit_limit: 0,
                closing_day: None,
                due_day: None,
                loan_monthly_rate: "0".to_string(),
                loan_min_payment: 0,
            },
        )
        .unwrap();
        assert!(db.delete_profile(with_data.id).is_err());
        assert!(db.get_profile(with_data.id).is_ok());
    }

    #[test]
    fn business_invoice_lifecycle() {
        let (mut db, pid, acc_id) = setup();
        let fav = db
            .create_favorecido(
                Some(pid),
                &Favorecido {
                    id: None,
                    name: "Cliente Um".to_string(),
                    kind: "customer".to_string(),
                    document: "12345678000190".to_string(),
                    phone: String::new(),
                    email: String::new(),
                    notes: String::new(),
                    active: true,
                    payment_terms_days: 30,
                    credit_limit: 500_000,
                },
            )
            .unwrap();
        let product = db
            .create_catalog_item(
                Some(pid),
                &CatalogItem {
                    id: None,
                    name: "Item Produto".to_string(),
                    kind: "product".to_string(),
                    unit_price: 10_000,
                    unit: "UN".to_string(),
                    description: String::new(),
                    tax_code: "CST 010".to_string(),
                    cnae_code: "4711301".to_string(),
                    service_code: "101".to_string(),
                    lc116_item: "10.02".to_string(),
                    nbs_code: "114061100".to_string(),
                    iss_rate_bp: 500,
                    ncm: "12345678".to_string(),
                    cest: "1234567".to_string(),
                    cfop: "5102".to_string(),
                    tax_regime_code: "102".to_string(),
                    tax_origin: "0".to_string(),
                    icms_rate_bp: 1800,
                    ipi_rate_bp: 0,
                    pis_rate_bp: 165,
                    cofins_rate_bp: 760,
                    gtin: "7891234567895".to_string(),
                    sku: "PROD-001".to_string(),
                    iss_exigibility: "1".to_string(),
                    service_municipality_code: "3550308".to_string(),
                    pis_cst: "01".to_string(),
                    cofins_cst: "01".to_string(),
                    c_class_trib: "000001".to_string(),
                    ibs_rate_bp: 100,
                    cbs_rate_bp: 88,
                    cst_ibs_cbs: "000".to_string(),
                    ibs_uf_rate_bp: 0,
                    ibs_mun_rate_bp: 100,
                    ibs_cbs_bc_reduction_bp: 0,
                    ibs_cbs_aliquot_reduction_bp: 6000,
                    ibs_cbs_presumed_credit_code: String::new(),
                    ibs_cbs_presumed_credit_bp: 0,
                    stock_qty_milli: 10_000,
                    min_stock_milli: 2_000,
                    active: true,
                },
            )
            .unwrap();
        let entry = db
            .create_time_entry(
                Some(pid),
                &TimeEntry {
                    id: None,
                    description: "Consultoria".to_string(),
                    work_date: IsoDate::parse("2026-11-28").unwrap(),
                    hours_milli: 2000,
                    hourly_rate: 5000,
                    favorecido_id: Some(fav.id),
                    cost_center_id: None,
                    invoice_id: None,
                },
            )
            .unwrap();

        let header = InvoiceHeader {
            favorecido_id: Some(fav.id),
            issue_date: "2026-12-01".to_string(),
            due_date: "2026-12-20".to_string(),
            account_id: Some(acc_id),
            category_id: None,
            cost_center_id: None,
            notes: String::new(),
            pix_key: "loja@exemplo.com".to_string(),
            discount_amount: 1000,
            doc_kind: "invoice".to_string(),
        };
        let specs = vec![
            InvoiceItemSpec {
                catalog_item_id: Some(product.id),
                time_entry_id: None,
                description: None,
                qty: Some("2".to_string()),
                unit_price: None,
                kind: None,
                tax_code: String::new(),
                ..Default::default()
            },
            InvoiceItemSpec {
                catalog_item_id: None,
                time_entry_id: entry.id,
                description: None,
                qty: None,
                unit_price: None,
                kind: None,
                tax_code: String::new(),
                ..Default::default()
            },
        ];
        let created = db.create_invoice(Some(pid), &header, &specs).unwrap();
        assert_eq!(created.status, "draft");
        assert_eq!(created.subtotal_amount, 30_000);
        assert_eq!(created.total_amount, 29_000);
        assert_eq!(created.items[0].line_total(), 20_000);
        assert_eq!(created.items[0].ncm, "12345678");
        assert_eq!(created.items[0].cfop, "5102");
        assert_eq!(created.items[0].icms_rate_bp, 1800);
        assert_eq!(created.items[0].gtin, "7891234567895");
        assert_eq!(created.items[0].sku, "PROD-001");
        assert_eq!(created.items[0].iss_exigibility, "1");
        assert_eq!(created.items[0].service_municipality_code, "3550308");
        assert_eq!(created.items[0].pis_cst, "01");
        assert_eq!(created.items[0].c_class_trib, "000001");
        assert_eq!(created.items[0].ibs_rate_bp, 100);
        assert_eq!(created.items[0].cbs_rate_bp, 88);
        assert_eq!(created.items[0].cst_ibs_cbs, "000");
        assert_eq!(created.items[0].ibs_mun_rate_bp, 100);
        assert_eq!(created.items[0].ibs_cbs_aliquot_reduction_bp, 6000);
        assert_eq!(created.items[1].kind, "time");
        // Horas vinculadas ao rascunho.
        assert_eq!(
            db.get_time_entry(entry.id.unwrap()).unwrap().invoice_id,
            Some(created.id)
        );

        let emitted = db.emit_invoice(created.id).unwrap();
        assert_eq!(emitted.status, "open");
        assert!(emitted.title_id.is_some());
        let title = db.get_title(emitted.title_id.unwrap()).unwrap();
        assert_eq!(title.title_type, "receivable");
        assert_eq!(title.amount, 29_000);
        assert_eq!(title.invoice_id, Some(created.id));
        assert_eq!(title.favorecido_id, Some(fav.id));
        // Estoque baixou 2 unidades.
        assert_eq!(db.get_catalog_item(product.id).unwrap().stock_qty, "8");

        // Pix da fatura usa o total e o txid FATURA{id}.
        let payload = db.pix_payload_for_invoice(created.id).unwrap().unwrap();
        assert!(payload.contains("290.00"), "{payload}");

        // Baixa total via transação + settle -> fatura paga.
        let payment = db
            .create_transaction(Some(pid), &txn(acc_id, 29_000, None))
            .unwrap();
        db.settle_title(title.id, payment.id).unwrap();
        assert_eq!(db.get_invoice(created.id).unwrap().status, "paid");

        // Demonstrativo do cliente sem abertos após a baixa total.
        let statement = db.customer_statement(Some(pid), fav.id).unwrap();
        assert_eq!(statement.totals.open_count, 0);
        assert_eq!(statement.totals.receivable_open, 0);

        // Cancelar restaura o estoque (nova fatura sem pagamento).
        let second = db
            .create_invoice(
                Some(pid),
                &header,
                &[InvoiceItemSpec {
                    catalog_item_id: Some(product.id),
                    time_entry_id: None,
                    description: None,
                    qty: Some("1".to_string()),
                    unit_price: None,
                    kind: None,
                    tax_code: String::new(),
                    ..Default::default()
                }],
            )
            .unwrap();
        db.emit_invoice(second.id).unwrap();
        assert_eq!(db.get_catalog_item(product.id).unwrap().stock_qty, "7");
        let cancelled = db.cancel_invoice(second.id).unwrap();
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(db.get_catalog_item(product.id).unwrap().stock_qty, "8");
    }

    fn nfe_xml(nnf9: &str, number: &str, dest_cnpj: &str) -> String {
        let base = format!("3526122800198300010855001{nnf9}100000123");
        assert_eq!(base.len(), 43);
        let key = format!(
            "NFe{}{}",
            base,
            money_core::access_key_check_digit(&base).unwrap()
        );
        r#"<?xml version="1.0" encoding="UTF-8"?>
<nfeProc xmlns="http://www.portalfiscal.inf.br/nfe"><NFe><infNFe Id="__CHAVE__" versao="4.00">
<ide><cUF>35</cUF><natOp>COMPRA</natOp><tpNF>1</tpNF><mod>55</mod><serie>1</serie><nNF>__NUM__</nNF><dhEmi>2026-12-10T09:30:00-03:00</dhEmi><tpAmb>1</tpAmb></ide>
<emit><CNPJ>28001983000108</CNPJ><xNome>FORNECEDOR TESTE LTDA</xNome><IE>123456789</IE></emit>
<dest><CNPJ>__DEST__</CNPJ><xNome>MINHA EMPRESA LTDA</xNome></dest>
<det nItem="1"><prod><cProd>F001</cProd><cEAN>7891234567895</cEAN><xProd>PARAFUSO</xProd><NCM>73180000</NCM><CEST>1234567</CEST><CFOP>5102</CFOP><uCom>UN</uCom><qCom>10.0000</qCom><vUnCom>5.0000000000</vUnCom><vProd>50.00</vProd></prod>
<imposto><ICMS><orig>0</orig><CST>000</CST><pICMS>18.00</pICMS></ICMS><PIS><CST>01</CST><pPIS>1.65</pPIS></PIS><COFINS><CST>01</CST><pCOFINS>7.60</pCOFINS></COFINS><IBSCBS><CST>000</CST><cClassTrib>000001</cClassTrib><gIBSMun><pIBSMun>0.1000</pIBSMun></gIBSMun><gCBS><pCBS>0.9000</pCBS></gCBS></IBSCBS></imposto></det>
<det nItem="2"><prod><cProd>F002</cProd><cEAN>SEM GTIN</cEAN><xProd>SUPORTE</xProd><NCM>12345678</NCM><CFOP>5102</CFOP><uCom>UN</uCom><qCom>2.5000</qCom><vUnCom>40.0000000000</vUnCom><vProd>100.00</vProd></prod>
<imposto><ICMS><orig>0</orig><CSOSN>102</CSOSN></ICMS></imposto></det>
<total><ICMSTot><vProd>150.00</vProd><vNF>150.00</vNF></ICMSTot></total>
<cobr><dup><nDup>001</nDup><dVenc>2027-01-10</dVenc><vDup>100.00</vDup></dup><dup><nDup>002</nDup><dVenc>2027-02-10</dVenc><vDup>50.00</vDup></dup></cobr>
</infNFe></NFe></nfeProc>"#
            .replace("__CHAVE__", &key)
            .replace("__NUM__", number)
            .replace("__DEST__", dest_cnpj)
    }

    #[test]
    fn nfe_import_creates_supplier_items_and_titles() {
        let (mut db, pid, acc_id) = setup();
        let nfe =
            money_core::parse_nfe_xml(&nfe_xml("000001234", "1234", "12345678000190")).unwrap();
        let result = db
            .import_nfe(Some(pid), &nfe, Some(acc_id), None, true)
            .unwrap();
        assert!(result.favorecido_created);
        assert_eq!(result.items_created, 2);
        assert_eq!(result.items_updated, 0);
        assert_eq!(result.titles_created, 2);
        assert_eq!(result.total_cents, 15_000);

        let fav = db.get_favorecido(result.favorecido_id).unwrap();
        assert_eq!(fav.kind, "supplier");
        assert_eq!(fav.document, "28001983000108");

        let titles = db.list_titles(Some(pid), Some(TitleStatus::Open)).unwrap();
        assert_eq!(titles.len(), 2);
        assert_eq!(titles[0].amount, 10_000);
        assert_eq!(titles[0].due_date, "2027-01-10");
        assert_eq!(titles[0].nfe_key, nfe.access_key);
        assert_eq!(titles[0].favorecido_id, Some(fav.id));

        let catalog = db.list_catalog_items(Some(pid), false).unwrap();
        let prod = catalog.iter().find(|i| i.sku == "F001").unwrap();
        assert_eq!(prod.ncm, "73180000");
        assert_eq!(prod.icms_rate_bp, 1800);
        assert_eq!(prod.pis_cst, "01");
        assert_eq!(prod.stock_qty, "10");

        // Reimportar a mesma chave é recusado e não duplica estoque.
        assert!(db
            .import_nfe(Some(pid), &nfe, Some(acc_id), None, true)
            .is_err());
        let catalog = db.list_catalog_items(Some(pid), false).unwrap();
        assert_eq!(
            catalog.iter().find(|i| i.sku == "F001").unwrap().stock_qty,
            "10"
        );

        // Destinatário divergente do CNPJ do perfil é recusado.
        db.update_profile(
            pid,
            &ProfileInput {
                name: "Pessoal".to_string(),
                kind: "personal".to_string(),
                cnpj: "11.222.333/0001-81".to_string(),
                ..Default::default()
            },
        )
        .unwrap();
        let nfe2 =
            money_core::parse_nfe_xml(&nfe_xml("000001235", "1235", "12345678000190")).unwrap();
        assert!(db.import_nfe(Some(pid), &nfe2, None, None, false).is_err());
    }

    #[test]
    fn quote_approval_moves_stock_and_billing() {
        let (mut db, pid, acc_id) = setup();
        let fav = db
            .create_favorecido(
                Some(pid),
                &Favorecido {
                    id: None,
                    name: "CLIENTE ORC".to_string(),
                    kind: "customer".to_string(),
                    document: String::new(),
                    phone: String::new(),
                    email: String::new(),
                    notes: String::new(),
                    active: true,
                    payment_terms_days: 0,
                    credit_limit: 0,
                },
            )
            .unwrap();
        let product = db
            .create_catalog_item(
                Some(pid),
                &CatalogItem {
                    id: None,
                    name: "PROD ORC".to_string(),
                    kind: "product".to_string(),
                    unit_price: 10_000,
                    unit: "UN".to_string(),
                    description: String::new(),
                    tax_code: String::new(),
                    cnae_code: String::new(),
                    service_code: String::new(),
                    lc116_item: String::new(),
                    nbs_code: String::new(),
                    iss_rate_bp: 0,
                    ncm: String::new(),
                    cest: String::new(),
                    cfop: String::new(),
                    tax_regime_code: String::new(),
                    tax_origin: "0".to_string(),
                    icms_rate_bp: 0,
                    ipi_rate_bp: 0,
                    pis_rate_bp: 0,
                    cofins_rate_bp: 0,
                    gtin: String::new(),
                    sku: String::new(),
                    iss_exigibility: "1".to_string(),
                    service_municipality_code: String::new(),
                    pis_cst: String::new(),
                    cofins_cst: String::new(),
                    c_class_trib: String::new(),
                    ibs_rate_bp: 0,
                    cbs_rate_bp: 0,
                    cst_ibs_cbs: String::new(),
                    ibs_uf_rate_bp: 0,
                    ibs_mun_rate_bp: 0,
                    ibs_cbs_bc_reduction_bp: 0,
                    ibs_cbs_aliquot_reduction_bp: 0,
                    ibs_cbs_presumed_credit_code: String::new(),
                    ibs_cbs_presumed_credit_bp: 0,
                    stock_qty_milli: 10_000,
                    min_stock_milli: 0,
                    active: true,
                },
            )
            .unwrap();
        let header = InvoiceHeader {
            favorecido_id: Some(fav.id),
            issue_date: "2026-12-01".to_string(),
            due_date: "2026-12-20".to_string(),
            account_id: Some(acc_id),
            category_id: None,
            cost_center_id: None,
            notes: String::new(),
            pix_key: String::new(),
            discount_amount: 0,
            doc_kind: "quote".to_string(),
        };
        let quote = db
            .create_invoice(
                Some(pid),
                &header,
                &[InvoiceItemSpec {
                    catalog_item_id: Some(product.id),
                    qty: Some("3".to_string()),
                    ..Default::default()
                }],
            )
            .unwrap();
        assert_eq!(quote.doc_kind, "quote");
        assert_eq!(quote.stored_status, "draft");
        // Orcamento NAO baixa estoque nem gera titulo.
        assert_eq!(db.get_catalog_item(product.id).unwrap().stock_qty, "10");
        assert!(db.invoice_title(quote.id).unwrap().is_none());
        assert!(db.emit_invoice(quote.id).is_err());
        let quotes = db.list_invoices(Some(pid), None, Some("quote")).unwrap();
        assert_eq!(quotes.len(), 1);
        assert!(db
            .list_invoices(Some(pid), None, Some("invoice"))
            .unwrap()
            .is_empty());

        // Aprovacao: vira fatura emitida (estoque baixa, titulo nasce).
        let approved = db.approve_quote(quote.id).unwrap();
        assert_eq!(approved.doc_kind, "invoice");
        assert_eq!(approved.status, "open");
        assert_eq!(db.get_catalog_item(product.id).unwrap().stock_qty, "7");
        let title = db.invoice_title(quote.id).unwrap().unwrap();
        assert_eq!(title.amount, 30_000);
        assert!(db.approve_quote(quote.id).is_err());

        // Orcamento pendente cancelado nao move estoque.
        let quote2 = db
            .create_invoice(
                Some(pid),
                &header,
                &[InvoiceItemSpec {
                    catalog_item_id: Some(product.id),
                    qty: Some("1".to_string()),
                    ..Default::default()
                }],
            )
            .unwrap();
        let cancelled = db.cancel_quote(quote2.id).unwrap();
        assert_eq!(cancelled.status, "cancelled");
        assert_eq!(cancelled.doc_kind, "quote");
        assert_eq!(db.get_catalog_item(product.id).unwrap().stock_qty, "7");
    }

    #[test]
    fn card_purchase_installments_and_invoice_payment() {
        let (mut db, pid, acc_id) = setup();
        let card = db
            .create_account(
                Some(pid),
                &Account {
                    id: None,
                    name: "Cartao Teste".to_string(),
                    account_type: AccountType::Credit,
                    initial_balance: 0,
                    active: true,
                    credit_limit: 100_000,
                    closing_day: Some(25),
                    due_day: Some(10),
                    loan_monthly_rate: "0".to_string(),
                    loan_min_payment: 0,
                },
            )
            .unwrap();
        let summaries = db
            .create_card_purchase(
                Some(pid),
                &CardPurchaseInput {
                    account_id: card.id,
                    date: "2026-12-10".to_string(),
                    description: "LOJA TESTE".to_string(),
                    amount_cents: 10_000,
                    installments: 3,
                    category_id: None,
                },
            )
            .unwrap();
        assert_eq!(summaries.len(), 3);
        assert_eq!(summaries[0].period_end, "2026-12-25");
        assert_eq!(summaries[0].due_date, "2027-01-11");
        assert_eq!(summaries[0].total_amount, 3334);
        assert_eq!(summaries[2].total_amount, 3333);
        assert_eq!(summaries[0].titles.len(), 1);
        assert_eq!(summaries[0].titles[0].installment_no, 1);
        assert_eq!(db.committed_for_account(card.id).unwrap(), 10_000);

        let paid = db
            .pay_card_invoice(summaries[0].id, acc_id, Some("2027-01-05"))
            .unwrap();
        assert_eq!(paid.status, "paid");
        assert_eq!(paid.remaining_amount, 0);
        assert_eq!(db.committed_for_account(card.id).unwrap(), 6_666);

        // Compra em conta que nao e cartao falha.
        assert!(db
            .create_card_purchase(
                Some(pid),
                &CardPurchaseInput {
                    account_id: acc_id,
                    date: "2026-12-10".to_string(),
                    description: "X".to_string(),
                    amount_cents: 1000,
                    installments: 1,
                    category_id: None,
                },
            )
            .is_err());
    }

    #[test]
    fn investment_events_position_and_dedup() {
        let (db, pid, _) = setup();
        let asset = db
            .create_investment_asset(
                Some(pid),
                &money_core::InvestmentAsset {
                    id: None,
                    ticker: "petr4".to_string(),
                    asset_class: "stock".to_string(),
                    name: "Petrobras".to_string(),
                    indexator: "prefixado".to_string(),
                    contracted_rate: "0".to_string(),
                    current_price_cents: Some(3000),
                    option_type: String::new(),
                    underlying_ticker: String::new(),
                    strike_price_cents: 0,
                    expiry_date: String::new(),
                    active: true,
                },
            )
            .unwrap();
        assert_eq!(asset.ticker, "PETR4");
        let ev = |qty: i64, price: i64, ext: &str| money_core::InvestmentEvent {
            id: None,
            asset_id: asset.id,
            date: IsoDate::parse("2026-11-05").unwrap(),
            event_type: "buy".to_string(),
            qty_milli: qty,
            unit_price_cents: price,
            amount_cents: 0,
            external_id: ext.to_string(),
            notes: String::new(),
        };
        let (e1, created1) = db
            .create_investment_event(Some(pid), &ev(10_000, 1000, "EXT1"))
            .unwrap();
        assert!(created1);
        let (e2, created2) = db
            .create_investment_event(Some(pid), &ev(10_000, 1000, "EXT1"))
            .unwrap();
        assert!(!created2);
        assert_eq!(e1.id, e2.id);
        db.create_investment_event(Some(pid), &ev(10_000, 2000, ""))
            .unwrap();

        let pos = db.investment_position(asset.id).unwrap();
        assert_eq!(pos.qty_milli, 20_000);
        assert_eq!(pos.avg_cost_milli_cents, 1_500_000);
        assert_eq!(pos.cost_basis_cents, 30_000);
        assert_eq!(pos.market_value_cents, Some(60_000));
        assert_eq!(pos.unrealized_gain_cents, Some(30_000));

        // Venda maior que a posicao falha.
        let sell = money_core::InvestmentEvent {
            event_type: "sell".to_string(),
            qty_milli: 30_000,
            unit_price_cents: 3000,
            ..ev(30_000, 3000, "")
        };
        assert!(db.create_investment_event(Some(pid), &sell).is_err());

        let portfolio = db.investment_portfolio(Some(pid)).unwrap();
        assert_eq!(portfolio.total_cost_cents, 30_000);
        assert_eq!(portfolio.total_market_cents, 60_000);
        assert_eq!(portfolio.allocation.len(), 1);
    }

    #[test]
    fn budget_monthly_priority_over_annual_share() {
        let (mut db, pid, acc_id) = setup();
        let cats = db
            .list_categories(Some(pid), Some(CategoryKind::Expense))
            .unwrap();
        let food = cats.iter().find(|c| c.name.contains("ALIMENTA")).unwrap();
        let mut expense = txn(acc_id, -5000, Some(food.id));
        expense.date = IsoDate::parse("2026-12-05").unwrap();
        db.create_transaction(Some(pid), &expense).unwrap();

        db.set_annual_budget(Some(pid), 2026, food.id, 120_000)
            .unwrap();
        let report = db.budget_report(Some(pid), 2026, 12, "expense").unwrap();
        let line = report.iter().find(|l| l.category_id == food.id).unwrap();
        assert_eq!(line.planned, 10_000); // cota anual/12
        assert_eq!(line.actual, 5000);
        assert_eq!(line.remaining, 5000);

        db.set_budget(Some(pid), 2026, 12, food.id, 8000).unwrap();
        let report = db.budget_report(Some(pid), 2026, 12, "expense").unwrap();
        let line = report.iter().find(|l| l.category_id == food.id).unwrap();
        assert_eq!(line.planned, 8000); // mensal registrado tem prioridade
        assert_eq!(line.remaining, 3000);
        assert_eq!(line.annual_planned, 120_000);
    }

    // ---------- testes aleatorizados (sementes fixas, reproduziveis) ----------

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 11
        }
        fn range(&mut self, max: u64) -> u64 {
            self.next() % max
        }
        fn between(&mut self, min: i64, max: i64) -> i64 {
            min + (self.next() % ((max - min + 1) as u64)) as i64
        }
    }

    fn rand_product(name: &str, unit_price: i64, stock_milli: i64) -> CatalogItem {
        CatalogItem {
            id: None,
            name: name.to_string(),
            kind: "product".to_string(),
            unit_price,
            unit: "UN".to_string(),
            description: String::new(),
            tax_code: String::new(),
            cnae_code: String::new(),
            service_code: String::new(),
            lc116_item: String::new(),
            nbs_code: String::new(),
            iss_rate_bp: 0,
            ncm: String::new(),
            cest: String::new(),
            cfop: String::new(),
            tax_regime_code: String::new(),
            tax_origin: "0".to_string(),
            icms_rate_bp: 0,
            ipi_rate_bp: 0,
            pis_rate_bp: 0,
            cofins_rate_bp: 0,
            gtin: String::new(),
            sku: String::new(),
            iss_exigibility: "1".to_string(),
            service_municipality_code: String::new(),
            pis_cst: String::new(),
            cofins_cst: String::new(),
            c_class_trib: String::new(),
            ibs_rate_bp: 0,
            cbs_rate_bp: 0,
            cst_ibs_cbs: String::new(),
            ibs_uf_rate_bp: 0,
            ibs_mun_rate_bp: 0,
            ibs_cbs_bc_reduction_bp: 0,
            ibs_cbs_aliquot_reduction_bp: 0,
            ibs_cbs_presumed_credit_code: String::new(),
            ibs_cbs_presumed_credit_bp: 0,
            stock_qty_milli: stock_milli,
            min_stock_milli: 0,
            active: true,
        }
    }

    #[test]
    fn randomized_card_purchases_and_payments_hold_invariants() {
        for seed in 0..25u64 {
            let (mut db, pid, acc_id) = setup();
            let mut rng = Lcg(0xCA9D_0000 + seed);
            let closing = Some(1 + rng.range(31) as u32);
            let due = if rng.range(2) == 0 {
                Some(1 + rng.range(28) as u32)
            } else {
                None
            };
            let card = db
                .create_account(
                    Some(pid),
                    &Account {
                        id: None,
                        name: "Cartao Rand".to_string(),
                        account_type: AccountType::Credit,
                        initial_balance: 0,
                        active: true,
                        credit_limit: 1_000_000,
                        closing_day: closing,
                        due_day: due,
                        loan_monthly_rate: "0".to_string(),
                        loan_min_payment: 0,
                    },
                )
                .unwrap();
            let mut committed: i64 = 0;
            for _ in 0..4 {
                let amount = rng.between(100, 500_000);
                let installments = 1 + rng.range(12) as i64;
                let month = 1 + rng.range(12) as u32;
                let day = 1 + rng.range(28) as u32;
                let date = format!("2026-{month:02}-{day:02}");
                let summaries = db
                    .create_card_purchase(
                        Some(pid),
                        &CardPurchaseInput {
                            account_id: card.id,
                            date,
                            description: "COMPRA RAND".to_string(),
                            amount_cents: amount,
                            installments,
                            category_id: None,
                        },
                    )
                    .unwrap();
                assert_eq!(summaries.len() as i64, installments, "seed {seed}");
                // O total da fatura inclui compras anteriores do mesmo ciclo;
                // a parcela desta compra é conferida pelo delta do comprometido abaixo.
                for s in &summaries {
                    assert!(s.due_date > s.period_end, "seed {seed}: {s:?}");
                }
                committed += amount;
                assert_eq!(
                    db.committed_for_account(card.id).unwrap(),
                    committed,
                    "seed {seed}"
                );
                if rng.range(2) == 0 {
                    let first = summaries[0].id;
                    let remaining_before = db.card_invoice_summary(first).unwrap().remaining_amount;
                    db.pay_card_invoice(first, acc_id, Some("2027-03-01"))
                        .unwrap();
                    committed -= remaining_before;
                    assert_eq!(
                        db.committed_for_account(card.id).unwrap(),
                        committed,
                        "seed {seed}"
                    );
                    assert_eq!(db.card_invoice_summary(first).unwrap().status, "paid");
                }
            }
        }
    }

    #[test]
    fn randomized_investment_trading_matches_model() {
        for seed in 0..15u64 {
            let (db, pid, _) = setup();
            let mut rng = Lcg(0x1A9E_0000 + seed);
            let class = if seed % 2 == 0 { "stock" } else { "cdb" };
            let asset = db
                .create_investment_asset(
                    Some(pid),
                    &money_core::InvestmentAsset {
                        id: None,
                        ticker: "RAND11".to_string(),
                        asset_class: class.to_string(),
                        name: "Ativo Rand".to_string(),
                        indexator: "prefixado".to_string(),
                        contracted_rate: "0".to_string(),
                        current_price_cents: Some(1234),
                        option_type: String::new(),
                        underlying_ticker: String::new(),
                        strike_price_cents: 0,
                        expiry_date: String::new(),
                        active: true,
                    },
                )
                .unwrap();
            let mut model_qty: i64 = 0;
            let mut buys_cost: i64 = 0;
            let mut proceeds: i64 = 0;
            let mut sells: i64 = 0;
            let mut income: i64 = 0;
            for step in 0..40i64 {
                let date = IsoDate::parse("2026-01-01").unwrap().add_days(step * 5);
                let mk =
                    |ty: &str, qty: i64, price: i64, amount: i64| money_core::InvestmentEvent {
                        id: None,
                        asset_id: asset.id,
                        date,
                        event_type: ty.to_string(),
                        qty_milli: qty,
                        unit_price_cents: price,
                        amount_cents: amount,
                        external_id: String::new(),
                        notes: String::new(),
                    };
                match rng.range(4) {
                    0 => {
                        let qty = rng.between(1000, 50_000);
                        let price = rng.between(100, 10_000);
                        db.create_investment_event(Some(pid), &mk("buy", qty, price, 0))
                            .unwrap();
                        model_qty += qty;
                        buys_cost += money_core::line_total_cents(qty, price);
                    }
                    1 => {
                        let qty = rng.between(1000, 60_000);
                        let price = rng.between(100, 10_000);
                        let result =
                            db.create_investment_event(Some(pid), &mk("sell", qty, price, 0));
                        if qty > model_qty {
                            assert!(result.is_err(), "seed {seed} step {step}");
                        } else {
                            result.unwrap();
                            model_qty -= qty;
                            proceeds += money_core::line_total_cents(qty, price);
                            sells += 1;
                        }
                    }
                    2 => {
                        let amount = rng.between(1, 5000);
                        db.create_investment_event(Some(pid), &mk("dividend", 0, 0, amount))
                            .unwrap();
                        income += amount;
                    }
                    _ => {
                        let factor = [500, 2000, 3000][(rng.range(3)) as usize];
                        db.create_investment_event(Some(pid), &mk("split", factor, 0, 0))
                            .unwrap();
                        model_qty = (model_qty * factor + 500) / 1000;
                    }
                }
                let pos = db.investment_position(asset.id).unwrap();
                assert_eq!(pos.qty_milli, model_qty, "seed {seed} step {step}");
                assert!(pos.cost_basis_cents >= 0);
                if model_qty == 0 {
                    assert_eq!(pos.cost_basis_cents, 0);
                }
            }
            let pos = db.investment_position(asset.id).unwrap();
            assert_eq!(pos.income_cents, income, "seed {seed}");
            if model_qty == 0 {
                // Realizado ao zerar: produtos - custos, com tolerancia de
                // truncamento do custo medio (<= 1 centavo por venda).
                let realized = pos.realized_gain_cents;
                let expected = proceeds - buys_cost;
                assert!(
                    (realized - expected).abs() <= sells + 5,
                    "seed {seed}: realizado {realized} esperado {expected}"
                );
            }
        }
    }

    #[test]
    fn randomized_budget_reports_match_independent_sums() {
        for seed in 0..10u64 {
            let (mut db, pid, acc_id) = setup();
            let mut rng = Lcg(0xB0D6_0000 + seed);
            let cats = db
                .list_categories(Some(pid), Some(CategoryKind::Expense))
                .unwrap();
            let mut annual: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
            for cat in cats.iter().take(3) {
                let value = rng.between(0, 240_000);
                annual.insert(cat.id, value);
                db.set_annual_budget(Some(pid), 2026, cat.id, value)
                    .unwrap();
            }
            let monthly_cat = cats[0].id;
            let monthly_value = rng.between(1000, 50_000);
            db.set_budget(Some(pid), 2026, 12, monthly_cat, monthly_value)
                .unwrap();

            let mut records: Vec<(i64, i64, i64)> = Vec::new(); // (mes, categoria, valor)
            for _ in 0..40 {
                let cat = &cats[(rng.range(cats.len() as u64)) as usize];
                let month = 1 + rng.range(12) as i64;
                let day = 1 + rng.range(28) as u32;
                let amount = rng.between(100, 20_000);
                let mut t = txn(acc_id, -amount, Some(cat.id));
                t.date = IsoDate {
                    year: 2026,
                    month: month as u32,
                    day,
                };
                db.create_transaction(Some(pid), &t).unwrap();
                records.push((month, cat.id, amount));
            }

            for month in [12i64, 6, 1] {
                let report = db.budget_report(Some(pid), 2026, month, "expense").unwrap();
                let mut total_actual_report = 0i64;
                for line in &report {
                    let expected_actual: i64 = records
                        .iter()
                        .filter(|(m, c, _)| *m == month && *c == line.category_id)
                        .map(|r| r.2)
                        .sum();
                    assert_eq!(
                        line.actual, expected_actual,
                        "seed {seed} mes {month} cat {}",
                        line.category_id
                    );
                    let expected_planned = if month == 12 && line.category_id == monthly_cat {
                        monthly_value
                    } else {
                        money_core::monthly_share(
                            annual.get(&line.category_id).copied().unwrap_or(0),
                            month as u32,
                        )
                        .unwrap()
                    };
                    assert_eq!(line.planned, expected_planned, "seed {seed} mes {month}");
                    assert_eq!(line.remaining, line.planned - line.actual);
                    total_actual_report += line.actual;
                }
                let expected_total: i64 = records
                    .iter()
                    .filter(|(m, _, _)| *m == month)
                    .map(|r| r.2)
                    .sum();
                assert_eq!(
                    total_actual_report, expected_total,
                    "seed {seed} mes {month}"
                );
            }
        }
    }

    #[test]
    fn randomized_quote_approval_and_invoice_stock_exactness() {
        for seed in 0..15u64 {
            let (mut db, pid, acc_id) = setup();
            let mut rng = Lcg(0x9007E0000u64.wrapping_add(seed));
            let _ = &mut rng;
            let fav = db
                .create_favorecido(
                    Some(pid),
                    &Favorecido {
                        id: None,
                        name: "CLIENTE RAND".to_string(),
                        kind: "customer".to_string(),
                        document: String::new(),
                        phone: String::new(),
                        email: String::new(),
                        notes: String::new(),
                        active: true,
                        payment_terms_days: 0,
                        credit_limit: 0,
                    },
                )
                .unwrap();
            let mut products = Vec::new();
            for i in 0..3 {
                let price = rng.between(500, 20_000);
                products.push(
                    db.create_catalog_item(
                        Some(pid),
                        &rand_product(&format!("PROD {i}"), price, 100_000),
                    )
                    .unwrap(),
                );
            }
            // Itens aleatorios distintos.
            let mut picks: Vec<usize> = vec![0, 1, 2];
            for i in (1..picks.len()).rev() {
                let j = (rng.range((i + 1) as u64)) as usize;
                picks.swap(i, j);
            }
            let take = 1 + (rng.range(3)) as usize;
            let mut specs = Vec::new();
            let mut expected_stock: Vec<i64> = vec![100_000; 3];
            let mut subtotal: i64 = 0;
            for &idx in picks.iter().take(take) {
                let units = rng.between(1, 20);
                let qty_milli = units * 1000;
                expected_stock[idx] -= qty_milli;
                subtotal += money_core::line_total_cents(qty_milli, products[idx].unit_price);
                specs.push(InvoiceItemSpec {
                    catalog_item_id: Some(products[idx].id),
                    qty: Some(format_qty_milli(qty_milli)),
                    ..Default::default()
                });
            }
            let discount = if subtotal > 100 {
                rng.between(0, subtotal / 4)
            } else {
                0
            };
            let header = InvoiceHeader {
                favorecido_id: Some(fav.id),
                issue_date: "2026-12-01".to_string(),
                due_date: "2026-12-20".to_string(),
                account_id: Some(acc_id),
                category_id: None,
                cost_center_id: None,
                notes: String::new(),
                pix_key: String::new(),
                discount_amount: discount,
                doc_kind: "quote".to_string(),
            };
            let quote = db.create_invoice(Some(pid), &header, &specs).unwrap();
            assert_eq!(quote.total_amount, subtotal - discount, "seed {seed}");
            for (i, product) in products.iter().enumerate() {
                assert_eq!(
                    db.get_catalog_item(product.id).unwrap().stock_qty,
                    format_qty_milli(100_000),
                    "seed {seed} estoque apos orcamento"
                );
                let _ = i;
            }
            assert!(db.invoice_title(quote.id).unwrap().is_none());

            if seed % 3 == 0 {
                let cancelled = db.cancel_quote(quote.id).unwrap();
                assert_eq!(cancelled.status, "cancelled");
                for product in &products {
                    assert_eq!(db.get_catalog_item(product.id).unwrap().stock_qty, "100");
                }
            } else {
                let approved = db.approve_quote(quote.id).unwrap();
                assert_eq!(approved.status, "open", "seed {seed}");
                for (idx, product) in products.iter().enumerate() {
                    assert_eq!(
                        db.get_catalog_item(product.id).unwrap().stock_qty,
                        format_qty_milli(expected_stock[idx]),
                        "seed {seed} estoque apos aprovacao prod {idx}"
                    );
                }
                assert_eq!(
                    db.invoice_title(quote.id).unwrap().unwrap().amount,
                    subtotal - discount,
                    "seed {seed}"
                );
            }
        }
    }

    #[test]
    fn randomized_title_partial_settlements() {
        for seed in 0..15u64 {
            let (mut db, pid, acc_id) = setup();
            let mut rng = Lcg(0x71720000u64.wrapping_add(seed).max(1));
            let amount = rng.between(10_000, 900_000);
            let title = db
                .create_title(
                    Some(pid),
                    &Title {
                        id: None,
                        title_type: TitleType::Payable,
                        description: "Titulo rand".to_string(),
                        amount,
                        due_date: IsoDate::parse("2026-12-20").unwrap(),
                        status: TitleStatus::Open,
                        account_id: Some(acc_id),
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
                    },
                )
                .unwrap();
            let mut paid: i64 = 0;
            while paid < amount {
                let pay = if rng.range(3) == 0 || paid == 0 && rng.range(2) == 0 {
                    amount - paid
                } else {
                    rng.between(1, amount - paid)
                };
                let payment = db
                    .create_transaction(Some(pid), &txn(acc_id, -pay, None))
                    .unwrap();
                let (settled, _) = db.settle_title(title.id, payment.id).unwrap();
                paid += pay;
                assert_eq!(settled.paid_amount, paid, "seed {seed}");
                assert_eq!(
                    settled.status,
                    if paid == amount { "paid" } else { "partial" },
                    "seed {seed}"
                );
            }
            // Baixa acima do saldo e recusada.
            let extra = db
                .create_transaction(Some(pid), &txn(acc_id, -1, None))
                .unwrap();
            assert!(db.settle_title(title.id, extra.id).is_err(), "seed {seed}");
        }
    }

    #[test]
    fn randomized_transactions_with_splits_balance() {
        for seed in 0..10u64 {
            let (mut db, pid, acc_id) = setup();
            let mut rng = Lcg(0x501170000u64.wrapping_add(seed).max(1));
            let cats = db
                .list_categories(Some(pid), Some(CategoryKind::Expense))
                .unwrap();
            let mut running: i64 = 0;
            for _ in 0..30 {
                let nsplit = 1 + (rng.range(3)) as usize;
                let mut chosen: Vec<i64> = Vec::new();
                while chosen.len() < nsplit {
                    let c = cats[(rng.range(cats.len() as u64)) as usize].id;
                    if !chosen.contains(&c) {
                        chosen.push(c);
                    }
                }
                let parts: Vec<i64> = chosen.iter().map(|_| rng.between(100, 10_000)).collect();
                let total: i64 = parts.iter().sum();
                let mut t = txn(acc_id, -total, None);
                t.splits = chosen
                    .iter()
                    .zip(parts.iter())
                    .map(|(cat, amount)| Split {
                        category_id: *cat,
                        amount: -*amount,
                        cost_center_id: None,
                    })
                    .collect();
                let created = db.create_transaction(Some(pid), &t).unwrap();
                assert_eq!(
                    created.splits.iter().map(|s| s.amount).sum::<i64>(),
                    -total,
                    "seed {seed}"
                );
                running -= total;
                // Soma dos splits divergente e recusada.
                let mut bad = txn(acc_id, -total + 1, None);
                bad.splits = t.splits.clone();
                assert!(
                    db.create_transaction(Some(pid), &bad).is_err(),
                    "seed {seed}"
                );
            }
            let txns = db
                .list_transactions(Some(pid), Some(acc_id), None, None)
                .unwrap();
            assert_eq!(txns.len(), 30);
            assert_eq!(
                txns.iter().map(|t| t.amount).sum::<i64>(),
                running,
                "seed {seed}"
            );
        }
    }

    fn random_nfe_xml(
        rng: &mut Lcg,
        emitter_doc: &str,
        number: i64,
        items: &[(i64, i64)], // (qty_milli, unit_price_cents)
        dup_amounts: &[i64],
    ) -> String {
        let nnf9 = format!("{number:09}");
        let base = format!("352612{emitter_doc}55001{nnf9}100000123");
        assert_eq!(base.len(), 43);
        let key = format!(
            "NFe{}{}",
            base,
            money_core::access_key_check_digit(&base).unwrap()
        );
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><nfeProc xmlns=\"http://www.portalfiscal.inf.br/nfe\"><NFe><infNFe Id=\"{key}\" versao=\"4.00\">"
        );
        xml.push_str(&format!(
            "<ide><cUF>35</cUF><tpNF>1</tpNF><mod>55</mod><serie>1</serie><nNF>{number}</nNF><dhEmi>2026-12-10T09:30:00-03:00</dhEmi></ide>"
        ));
        xml.push_str(&format!(
            "<emit><CNPJ>{emitter_doc}</CNPJ><xNome>FORNECEDOR RAND LTDA</xNome><IE>111</IE></emit><dest><CNPJ>12345678000190</CNPJ><xNome>DEST RAND</xNome></dest>"
        ));
        let mut total_prod: i64 = 0;
        for (i, (qty_milli, price)) in items.iter().enumerate() {
            let line = money_core::line_total_cents(*qty_milli, *price);
            total_prod += line;
            let qty_text = format_qty_milli(*qty_milli);
            let price_text = format!("{}.{:02}", price / 100, price.abs() % 100);
            xml.push_str(&format!(
                "<det nItem=\"{}\"><prod><cProd>F{i}</cProd><cEAN></cEAN><xProd>ITEM RAND {i}</xProd><NCM>12345678</NCM><CFOP>5102</CFOP><uCom>UN</uCom><qCom>{qty_text}</qCom><vUnCom>{price_text}</vUnCom><vProd>{}.{:02}</vProd></prod><imposto><ICMS><orig>0</orig><CST>000</CST><pICMS>18.00</pICMS></ICMS></imposto></det>",
                i + 1,
                line / 100,
                line.abs() % 100
            ));
        }
        let _ = rng;
        xml.push_str(&format!(
            "<total><ICMSTot><vProd>{}.{:02}</vProd><vNF>{}.{:02}</vNF></ICMSTot></total>",
            total_prod / 100,
            total_prod.abs() % 100,
            total_prod / 100,
            total_prod.abs() % 100
        ));
        xml.push_str("<cobr>");
        for (i, amount) in dup_amounts.iter().enumerate() {
            xml.push_str(&format!(
                "<dup><nDup>{:03}</nDup><dVenc>2027-{:02}-10</dVenc><vDup>{}.{:02}</vDup></dup>",
                i + 1,
                1 + (i % 12),
                amount / 100,
                amount.abs() % 100
            ));
        }
        xml.push_str("</cobr></infNFe></NFe></nfeProc>");
        xml
    }

    #[test]
    fn randomized_nfe_import_matches_generated_xml() {
        for seed in 0..12u64 {
            let (mut db, pid, acc_id) = setup();
            let mut rng = Lcg(0xAF300000u64.wrapping_add(seed).max(1));
            let emitter_doc = format!(
                "{:014}",
                1_000_000_000_000_u64 + rng.next() % 80_000_000_000_000
            );
            let n_items = 1 + (rng.range(4)) as usize;
            let items: Vec<(i64, i64)> = (0..n_items)
                .map(|_| (rng.between(1000, 50_000), rng.between(100, 9999)))
                .collect();
            let total_prod: i64 = items
                .iter()
                .map(|(q, p)| money_core::line_total_cents(*q, *p))
                .sum();
            let n_dups = 1 + (rng.range(3)) as i64;
            let dup_amounts = money_core::installment_amounts(total_prod, n_dups).unwrap();
            let xml = random_nfe_xml(
                &mut rng,
                &emitter_doc,
                1000 + seed as i64,
                &items,
                &dup_amounts,
            );
            let nfe = money_core::parse_nfe_xml(&xml).unwrap();
            assert_eq!(nfe.total, total_prod, "seed {seed}");
            assert_eq!(nfe.items.len(), n_items, "seed {seed}");

            let result = db
                .import_nfe(Some(pid), &nfe, Some(acc_id), None, true)
                .unwrap();
            assert_eq!(result.titles_created, dup_amounts.len(), "seed {seed}");
            assert_eq!(result.total_cents, total_prod, "seed {seed}");
            assert_eq!(result.items_created, n_items, "seed {seed}");
            assert!(
                db.import_nfe(Some(pid), &nfe, Some(acc_id), None, true)
                    .is_err(),
                "seed {seed}"
            );

            let titles = db
                .title_by_nfe_key(Some(pid), &nfe.access_key)
                .unwrap()
                .unwrap();
            assert_eq!(titles.amount, dup_amounts[0], "seed {seed}");
            let catalog = db.list_catalog_items(Some(pid), false).unwrap();
            for (i, (qty_milli, _)) in items.iter().enumerate() {
                let row = catalog.iter().find(|c| c.sku == format!("F{i}")).unwrap();
                assert_eq!(
                    row.stock_qty,
                    format_qty_milli(*qty_milli),
                    "seed {seed} item {i}"
                );
            }
        }
    }

    #[test]
    fn legacy_migration_copies_once_and_preserves_source() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let dir =
            std::env::temp_dir().join(format!("money2026-legacy-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("money99.sqlite");
        let dest = dir.join("money2026.sqlite");
        // Banco "legado" com dados.
        {
            let mut db = Db::open(src.to_str().unwrap()).unwrap();
            db.create_profile("Pessoal", "personal", 0).unwrap();
            assert_eq!(db.list_profiles().unwrap().len(), 1);
        }
        // Candidatos na ordem do legado Python.
        let candidates = legacy_database_candidates(
            &dir.join("cwd"),
            Some(&dir.join("exe")),
            Some(&dir.join("appdata")),
        );
        assert_eq!(
            candidates[0],
            dir.join("cwd").join("data").join("money99.sqlite")
        );
        assert_eq!(
            candidates[1],
            dir.join("exe").join("data").join("money99.sqlite")
        );
        assert_eq!(
            candidates[2],
            dir.join("appdata").join("Money99").join("money99.sqlite")
        );

        assert!(migrate_legacy_database(&dest, std::slice::from_ref(&src)).unwrap());
        assert!(src.exists(), "original nao pode ser tocado");
        {
            let db = Db::open(dest.to_str().unwrap()).unwrap();
            assert_eq!(db.list_profiles().unwrap().len(), 1);
            assert_eq!(db.list_categories(None, None).unwrap().len(), 12);
        }
        // Segunda chamada nao sobrescreve um banco com dados.
        assert!(!migrate_legacy_database(&dest, std::slice::from_ref(&src)).unwrap());
        // Sem candidato valido: nada migra.
        let dest2 = dir.join("novo.sqlite");
        assert!(!migrate_legacy_database(&dest2, &[dir.join("inexistente.sqlite")]).unwrap());
        assert!(!dest2.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auth_login_flow_and_legacy_python_vector() {
        // Vetor gerado pelo Python (hashlib.pbkdf2_hmac, salt "00"*16, 200k iteracoes).
        let legacy_hash =
            "pbkdf2_sha256$200000$87afad1547249fd584dd3c6d583a133a013a700d2580517eb2bf00d376a50a10";
        assert!(verify_password(
            "senha-teste",
            legacy_hash,
            &"00".repeat(16)
        ));
        assert!(!verify_password("errada", legacy_hash, &"00".repeat(16)));
        assert!(!verify_password("senha-teste", "formato-invalido", "00"));

        let (db, _pid, _) = setup();
        assert_eq!(db.count_users().unwrap(), 0);
        let user = db.create_user("Rogerio", "senha123").unwrap();
        assert_eq!(user.username, "ROGERIO");
        assert!(user.password_hash.starts_with("pbkdf2_sha256$200000$"));
        assert!(!user.password_hash.contains("senha123"));
        assert_eq!(user.salt.len(), 32);
        // Usuario unico local: segundo cadastro e recusado.
        assert!(db.create_user("Outro", "senha123").is_err());
        assert!(db.authenticate("rogerio", "senha123").unwrap().is_some());
        assert!(db.authenticate("ROGERIO", "errada").unwrap().is_none());
        assert!(db.authenticate("ninguem", "senha123").unwrap().is_none());

        // Redefinicao local: senha antiga deixa de funcionar, nova entra.
        let reset = db.reset_user_password("nova-senha-1").unwrap();
        assert_eq!(reset.username, "ROGERIO");
        assert!(db.authenticate("rogerio", "senha123").unwrap().is_none());
        assert!(db
            .authenticate("rogerio", "nova-senha-1")
            .unwrap()
            .is_some());
        assert!(db.reset_user_password("curta").is_err());

        // Troca autenticada: exige a senha atual; a antiga deixa de valer.
        assert!(db.change_user_password("errada", "outra-senha-2").is_err());
        assert!(db.change_user_password("nova-senha-1", "curta").is_err());
        let changed = db
            .change_user_password("nova-senha-1", "outra-senha-2")
            .unwrap();
        assert_eq!(changed.username, "ROGERIO");
        assert!(db
            .authenticate("rogerio", "nova-senha-1")
            .unwrap()
            .is_none());
        assert!(db
            .authenticate("rogerio", "outra-senha-2")
            .unwrap()
            .is_some());
    }

    #[test]
    fn card_invoice_payment_from_existing_transaction() {
        let (mut db, pid, acc_id) = setup();
        let card = db
            .create_account(
                Some(pid),
                &Account {
                    id: None,
                    name: "Cartao Teste".to_string(),
                    account_type: AccountType::Credit,
                    initial_balance: 0,
                    active: true,
                    credit_limit: 100_000,
                    closing_day: Some(25),
                    due_day: Some(10),
                    loan_monthly_rate: "0".to_string(),
                    loan_min_payment: 0,
                },
            )
            .unwrap();
        let summaries = db
            .create_card_purchase(
                Some(pid),
                &CardPurchaseInput {
                    account_id: card.id,
                    date: "2026-12-10".to_string(),
                    description: "LOJA TESTE".to_string(),
                    amount_cents: 10_000,
                    installments: 3,
                    category_id: None,
                },
            )
            .unwrap();
        let (inv1, inv2, inv3) = (summaries[0].id, summaries[1].id, summaries[2].id);

        // Lancamento existente cobrindo exatamente a 1a parcela: vincula sem dividir.
        let pay1 = db
            .create_transaction(Some(pid), &txn(acc_id, -3334, None))
            .unwrap();
        let paid1 = db.pay_card_invoice_with_transaction(inv1, pay1.id).unwrap();
        assert_eq!(paid1.status, "paid");
        let linked = db.get_transaction(pay1.id).unwrap();
        assert_eq!(linked.amount, -3334);
        assert!(linked.title_id.is_some());

        // Segunda compra no mesmo ciclo da fatura 2: ela passa a ter 2 titulos.
        db.create_card_purchase(
            Some(pid),
            &CardPurchaseInput {
                account_id: card.id,
                date: "2026-12-28".to_string(),
                description: "LOJA EXTRA".to_string(),
                amount_cents: 2000,
                installments: 1,
                category_id: None,
            },
        )
        .unwrap();
        assert_eq!(db.card_invoice_summary(inv2).unwrap().total_amount, 5333);

        // Lancamento existente cobrindo a parcela antiga e parte da nova:
        // divide entre os dois titulos da fatura, preservando o total.
        let pay2 = db
            .create_transaction(Some(pid), &txn(acc_id, -5000, None))
            .unwrap();
        let paid2 = db.pay_card_invoice_with_transaction(inv2, pay2.id).unwrap();
        assert_eq!(paid2.remaining_amount, 333);
        // O original foi dividido: nao existe mais lancamento de -5000
        // (o SQLite pode reutilizar o id no primeiro lancamento gerado).
        let after_split = db
            .list_transactions(Some(pid), Some(acc_id), None, None)
            .unwrap();
        assert!(!after_split.iter().any(|t| t.amount == -5000));
        // Soma dos debitos gerados preserva o total do lancamento original.
        let bank_txns = db
            .list_transactions(Some(pid), Some(acc_id), None, None)
            .unwrap();
        let generated: i64 = bank_txns
            .iter()
            .filter(|t| t.description.to_uppercase().contains("FATURA CARTÃO"))
            .map(|t| t.amount)
            .sum();
        assert_eq!(generated, -5000);

        // Entrada (positivo), ja vinculado e valor maior que o saldo: recusados.
        let positive = db
            .create_transaction(Some(pid), &txn(acc_id, 1666, None))
            .unwrap();
        assert!(db
            .pay_card_invoice_with_transaction(inv3, positive.id)
            .is_err());
        let too_big = db
            .create_transaction(Some(pid), &txn(acc_id, -999_999, None))
            .unwrap();
        assert!(db
            .pay_card_invoice_with_transaction(inv3, too_big.id)
            .is_err());
        assert!(db.pay_card_invoice_with_transaction(inv3, pay1.id).is_err());
        assert_eq!(
            db.card_invoice_summary(inv3).unwrap().remaining_amount,
            3333
        );
    }

    #[test]
    fn set_current_price_updates_market_value() {
        let (db, pid, _) = setup();
        let asset = db
            .create_investment_asset(
                Some(pid),
                &money_core::InvestmentAsset {
                    id: None,
                    ticker: "BTC".to_string(),
                    asset_class: "crypto".to_string(),
                    name: "Bitcoin".to_string(),
                    indexator: "prefixado".to_string(),
                    contracted_rate: "0".to_string(),
                    current_price_cents: None,
                    option_type: String::new(),
                    underlying_ticker: String::new(),
                    strike_price_cents: 0,
                    expiry_date: String::new(),
                    active: true,
                },
            )
            .unwrap();
        db.create_investment_event(
            Some(pid),
            &money_core::InvestmentEvent {
                id: None,
                asset_id: asset.id,
                date: IsoDate::parse("2026-11-10").unwrap(),
                event_type: "buy".to_string(),
                qty_milli: 500,
                unit_price_cents: 50_000_000,
                amount_cents: 0,
                external_id: String::new(),
                notes: String::new(),
            },
        )
        .unwrap();
        assert_eq!(
            db.investment_position(asset.id).unwrap().market_value_cents,
            None
        );
        db.set_asset_current_price(asset.id, 60_000_000).unwrap();
        let pos = db.investment_position(asset.id).unwrap();
        assert_eq!(pos.market_value_cents, Some(30_000_000));

        // Simbolo de cotacao: cripto sem sufixo digitado ganha -USD.
        let core = money_core::InvestmentAsset {
            id: None,
            ticker: "BTC".to_string(),
            asset_class: "crypto".to_string(),
            name: String::new(),
            indexator: "prefixado".to_string(),
            contracted_rate: "0".to_string(),
            current_price_cents: None,
            option_type: String::new(),
            underlying_ticker: String::new(),
            strike_price_cents: 0,
            expiry_date: String::new(),
            active: true,
        };
        assert_eq!(money_core::quote_symbol(&core), "BTC-USD");
    }

    #[test]
    fn reports_pdf_is_valid_and_contains_data() {
        let (mut db, pid, acc_id) = setup();
        let cats = db
            .list_categories(Some(pid), Some(CategoryKind::Expense))
            .unwrap();
        let food = cats.iter().find(|c| c.name.contains("ALIMENTA")).unwrap();
        db.create_transaction(Some(pid), &txn(acc_id, -5000, Some(food.id)))
            .unwrap();
        let dir = std::env::temp_dir().join(format!("money2026-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("relatorio.pdf");
        db.export_reports_pdf(Some(pid), &dest).unwrap();
        let bytes = std::fs::read(&dest).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.windows(b"ALIMENTA".len()).any(|w| w == b"ALIMENTA"));
        assert!(bytes
            .windows(b"Money 2026".len())
            .any(|w| w == b"Money 2026"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_db_without_external_id_opens_and_migrates() {
        // Bancos legados (user_version < 10) não têm transactions.external_id
        // nem updated_at: Db::open deve adicionar as colunas ANTES de criar
        // o índice único, sem perder os dados existentes.
        let dir = std::env::temp_dir().join(format!(
            "money2026-legacy-old-schema-{}-{}",
            std::process::id(),
            Local::now().format("%Y%m%d%H%M%S")
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("money99.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "PRAGMA user_version = 5;
                 CREATE TABLE profiles (
                     id INTEGER PRIMARY KEY,
                     name VARCHAR(120) NOT NULL,
                     kind VARCHAR(20) NOT NULL DEFAULT 'personal',
                     cnpj VARCHAR(20) NOT NULL DEFAULT '',
                     legal_name VARCHAR(200) NOT NULL DEFAULT '',
                     trade_name VARCHAR(200) NOT NULL DEFAULT '',
                     opened_on VARCHAR(10) NOT NULL DEFAULT '',
                     annual_limit INTEGER NOT NULL DEFAULT 0,
                     activity VARCHAR(20) NOT NULL DEFAULT 'servicos',
                     active BOOLEAN NOT NULL DEFAULT 1
                 );
                 CREATE TABLE accounts (
                     id INTEGER PRIMARY KEY,
                     profile_id INTEGER REFERENCES profiles(id),
                     name VARCHAR(120) NOT NULL,
                     type VARCHAR(20) NOT NULL DEFAULT 'bank',
                     initial_balance INTEGER NOT NULL DEFAULT 0,
                     active BOOLEAN NOT NULL DEFAULT 1,
                     credit_limit INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE TABLE categories (
                     id INTEGER PRIMARY KEY,
                     profile_id INTEGER REFERENCES profiles(id),
                     name VARCHAR(120) NOT NULL,
                     kind VARCHAR(10) NOT NULL,
                     parent_id INTEGER REFERENCES categories(id)
                 );
                 CREATE TABLE transactions (
                     id INTEGER PRIMARY KEY,
                     profile_id INTEGER REFERENCES profiles(id),
                     date VARCHAR(10) NOT NULL,
                     description VARCHAR(240) NOT NULL DEFAULT '',
                     account_id INTEGER NOT NULL REFERENCES accounts(id),
                     amount INTEGER NOT NULL,
                     category_id INTEGER REFERENCES categories(id),
                     transfer_account_id INTEGER REFERENCES accounts(id),
                     notes TEXT NOT NULL DEFAULT '',
                     reconciled BOOLEAN NOT NULL DEFAULT 0,
                     doc_issued BOOLEAN NOT NULL DEFAULT 0
                 );
                 CREATE TABLE splits (
                     id INTEGER PRIMARY KEY,
                     transaction_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
                     category_id INTEGER NOT NULL REFERENCES categories(id),
                     amount INTEGER NOT NULL
                 );
                 CREATE TABLE titles (
                     id INTEGER PRIMARY KEY,
                     profile_id INTEGER REFERENCES profiles(id),
                     type VARCHAR(12) NOT NULL DEFAULT 'payable',
                     description VARCHAR(240) NOT NULL DEFAULT '',
                     amount INTEGER NOT NULL,
                     due_date VARCHAR(10) NOT NULL,
                     status VARCHAR(12) NOT NULL DEFAULT 'open',
                     account_id INTEGER REFERENCES accounts(id),
                     category_id INTEGER REFERENCES categories(id),
                     cost_center_id INTEGER,
                     favorecido VARCHAR(160) NOT NULL DEFAULT '',
                     favorecido_id INTEGER,
                     notes TEXT NOT NULL DEFAULT '',
                     paid_date VARCHAR(10) NOT NULL DEFAULT '',
                     paid_amount INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE TABLE favorecidos (
                     id INTEGER PRIMARY KEY,
                     profile_id INTEGER REFERENCES profiles(id),
                     name VARCHAR(160) NOT NULL,
                     kind VARCHAR(12) NOT NULL DEFAULT 'supplier',
                     document VARCHAR(20) NOT NULL DEFAULT '',
                     phone VARCHAR(40) NOT NULL DEFAULT '',
                     email VARCHAR(160) NOT NULL DEFAULT '',
                     notes TEXT NOT NULL DEFAULT '',
                     active BOOLEAN NOT NULL DEFAULT 1
                 );
                 INSERT INTO profiles (id, name, kind) VALUES (1, 'PESSOAL', 'personal');
                 INSERT INTO accounts (id, profile_id, name) VALUES (1, 1, 'Conta legada');
                 INSERT INTO transactions (id, profile_id, date, description, account_id, amount)
                 VALUES (1, 1, '2026-01-15', 'Lancamento legado', 1, -12345);
                 INSERT INTO titles (id, profile_id, description, amount, due_date)
                 VALUES (1, 1, 'Titulo legado', 50000, '2026-02-01');
                 INSERT INTO favorecidos (id, profile_id, name) VALUES (1, 1, 'Fornecedor legado');",
            )
            .unwrap();
        }
        let db = Db::open(path.to_str().unwrap()).unwrap();
        let profiles = db.list_profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        let txns = db
            .list_transactions(Some(profiles[0].id), None, None, None)
            .unwrap();
        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].amount, -12_345);
        // Tabelas legadas existentes ganham as colunas consultadas pelo Rust.
        let accounts = db.list_accounts(Some(profiles[0].id)).unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].name, "Conta legada");
        assert_eq!(accounts[0].closing_day, None);
        let titles = db.list_titles(Some(profiles[0].id), None).unwrap();
        assert_eq!(titles.len(), 1);
        assert_eq!(titles[0].amount, 50_000);
        let favorecidos = db.list_favorecidos(Some(profiles[0].id), false).unwrap();
        assert_eq!(favorecidos.len(), 1);
        assert_eq!(favorecidos[0].credit_limit, 0);
        let uv: i64 = db
            .connection()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(uv, crate::SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_id_uniqueness() {
        let (mut db, pid, acc_id) = setup();
        let mut first = txn(acc_id, -1_000, None);
        first.external_id = "fit-1".to_string();
        db.create_transaction(Some(pid), &first).unwrap();
        let mut second = txn(acc_id, -1_000, None);
        second.external_id = "fit-1".to_string();
        assert!(db.create_transaction(Some(pid), &second).is_err());
        assert!(db
            .get_transaction_by_external_id(acc_id, "fit-1")
            .unwrap()
            .is_some());
    }
}
