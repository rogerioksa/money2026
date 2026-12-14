//! Schema SQLite aditivo e pragmas de integridade/concorrência.
//!
//! Colunas idênticas às do app Python para as entidades do núcleo
//! (profiles, accounts, categories, transactions, splits, titles,
//! reconcile_sessions, users). Tabelas de fases posteriores do Python
//! (investments, invoices etc.) permanecem intactas num banco existente.

use crate::error::DbResult;
use crate::SCHEMA_VERSION;
use rusqlite::Connection;

pub fn apply_pragmas(conn: &Connection) -> DbResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA synchronous = NORMAL;",
    )?;
    Ok(())
}

pub fn init_schema(conn: &Connection) -> DbResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS profiles (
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
        CREATE TABLE IF NOT EXISTS accounts (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            name VARCHAR(120) NOT NULL,
            type VARCHAR(20) NOT NULL DEFAULT 'bank',
            initial_balance INTEGER NOT NULL DEFAULT 0,
            active BOOLEAN NOT NULL DEFAULT 1,
            credit_limit INTEGER NOT NULL DEFAULT 0,
            closing_day INTEGER,
            due_day INTEGER,
            loan_rate VARCHAR(20) NOT NULL DEFAULT '',
            loan_min_payment INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS ix_accounts_profile ON accounts(profile_id);
        CREATE TABLE IF NOT EXISTS categories (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            name VARCHAR(120) NOT NULL,
            kind VARCHAR(10) NOT NULL,
            parent_id INTEGER REFERENCES categories(id)
        );
        CREATE INDEX IF NOT EXISTS ix_categories_profile ON categories(profile_id);
        CREATE TABLE IF NOT EXISTS reconcile_sessions (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            account_id INTEGER NOT NULL REFERENCES accounts(id),
            statement_date VARCHAR(10) NOT NULL DEFAULT '',
            statement_balance INTEGER NOT NULL DEFAULT 0,
            status VARCHAR(12) NOT NULL DEFAULT 'open',
            created_at VARCHAR(19) NOT NULL DEFAULT '',
            closed_at VARCHAR(19) NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS transactions (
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
            reconciled_at VARCHAR(19) NOT NULL DEFAULT '',
            reconcile_session_id INTEGER REFERENCES reconcile_sessions(id),
            doc_issued BOOLEAN NOT NULL DEFAULT 0,
            cost_center_id INTEGER,
            title_id INTEGER,
            external_id VARCHAR(120) NOT NULL DEFAULT '',
            updated_at VARCHAR(19) NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS ix_transactions_profile_description
            ON transactions(profile_id, description);
        -- O índice único de external_id é criado DEPOIS do add_column_if_missing
        -- abaixo (bancos legados ainda não têm a coluna).
        CREATE TABLE IF NOT EXISTS splits (
            id INTEGER PRIMARY KEY,
            transaction_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
            category_id INTEGER NOT NULL REFERENCES categories(id),
            amount INTEGER NOT NULL,
            cost_center_id INTEGER
        );
        CREATE TABLE IF NOT EXISTS titles (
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
            paid_amount INTEGER NOT NULL DEFAULT 0,
            recurrence_id VARCHAR(32) NOT NULL DEFAULT '',
            recurrence_kind VARCHAR(20) NOT NULL DEFAULT '',
            recurrence_interval VARCHAR(12) NOT NULL DEFAULT '',
            installment_no INTEGER NOT NULL DEFAULT 1,
            installment_total INTEGER NOT NULL DEFAULT 1,
            invoice_id INTEGER,
            card_invoice_id INTEGER,
            updated_at VARCHAR(19) NOT NULL DEFAULT '',
            nfe_key VARCHAR(44) NOT NULL DEFAULT ''
        );
        -- O índice de recurrence_id é criado depois do add_column_if_missing
        -- de titles (bancos legados ainda não têm a coluna).
        CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY,
            username VARCHAR(120) NOT NULL UNIQUE,
            password_hash VARCHAR(255) NOT NULL DEFAULT '',
            salt VARCHAR(64) NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS favorecidos (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            name VARCHAR(160) NOT NULL,
            kind VARCHAR(12) NOT NULL DEFAULT 'supplier',
            document VARCHAR(20) NOT NULL DEFAULT '',
            phone VARCHAR(40) NOT NULL DEFAULT '',
            email VARCHAR(160) NOT NULL DEFAULT '',
            notes TEXT NOT NULL DEFAULT '',
            active BOOLEAN NOT NULL DEFAULT 1,
            payment_terms_days INTEGER NOT NULL DEFAULT 0,
            credit_limit INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS ix_favorecidos_profile ON favorecidos(profile_id);
        CREATE TABLE IF NOT EXISTS catalog_items (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            name VARCHAR(160) NOT NULL,
            kind VARCHAR(12) NOT NULL DEFAULT 'product',
            unit_price INTEGER NOT NULL DEFAULT 0,
            unit VARCHAR(20) NOT NULL DEFAULT 'UN',
            description VARCHAR(240) NOT NULL DEFAULT '',
            tax_code VARCHAR(60) NOT NULL DEFAULT '',
            cnae_code VARCHAR(20) NOT NULL DEFAULT '',
            service_code VARCHAR(40) NOT NULL DEFAULT '',
            lc116_item VARCHAR(20) NOT NULL DEFAULT '',
            nbs_code VARCHAR(20) NOT NULL DEFAULT '',
            iss_rate_bp INTEGER NOT NULL DEFAULT 0,
            ncm VARCHAR(20) NOT NULL DEFAULT '',
            cest VARCHAR(20) NOT NULL DEFAULT '',
            cfop VARCHAR(10) NOT NULL DEFAULT '',
            tax_regime_code VARCHAR(10) NOT NULL DEFAULT '',
            tax_origin VARCHAR(4) NOT NULL DEFAULT '0',
            icms_rate_bp INTEGER NOT NULL DEFAULT 0,
            ipi_rate_bp INTEGER NOT NULL DEFAULT 0,
            pis_rate_bp INTEGER NOT NULL DEFAULT 0,
            cofins_rate_bp INTEGER NOT NULL DEFAULT 0,
            gtin VARCHAR(20) NOT NULL DEFAULT '',
            sku VARCHAR(60) NOT NULL DEFAULT '',
            iss_exigibility VARCHAR(4) NOT NULL DEFAULT '1',
            service_municipality_code VARCHAR(10) NOT NULL DEFAULT '',
            pis_cst VARCHAR(4) NOT NULL DEFAULT '',
            cofins_cst VARCHAR(4) NOT NULL DEFAULT '',
            c_class_trib VARCHAR(10) NOT NULL DEFAULT '',
            ibs_rate_bp INTEGER NOT NULL DEFAULT 0,
            cbs_rate_bp INTEGER NOT NULL DEFAULT 0,
            cst_ibs_cbs VARCHAR(6) NOT NULL DEFAULT '',
            ibs_uf_rate_bp INTEGER NOT NULL DEFAULT 0,
            ibs_mun_rate_bp INTEGER NOT NULL DEFAULT 0,
            ibs_cbs_bc_reduction_bp INTEGER NOT NULL DEFAULT 0,
            ibs_cbs_aliquot_reduction_bp INTEGER NOT NULL DEFAULT 0,
            ibs_cbs_presumed_credit_code VARCHAR(10) NOT NULL DEFAULT '',
            ibs_cbs_presumed_credit_bp INTEGER NOT NULL DEFAULT 0,
            stock_qty VARCHAR(30) NOT NULL DEFAULT '0',
            min_stock VARCHAR(30) NOT NULL DEFAULT '0',
            active BOOLEAN NOT NULL DEFAULT 1
        );
        CREATE INDEX IF NOT EXISTS ix_catalog_profile ON catalog_items(profile_id);
        CREATE TABLE IF NOT EXISTS invoices (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            favorecido_id INTEGER REFERENCES favorecidos(id),
            issue_date VARCHAR(10) NOT NULL DEFAULT '',
            due_date VARCHAR(10) NOT NULL DEFAULT '',
            status VARCHAR(12) NOT NULL DEFAULT 'draft',
            account_id INTEGER REFERENCES accounts(id),
            category_id INTEGER REFERENCES categories(id),
            cost_center_id INTEGER,
            notes TEXT NOT NULL DEFAULT '',
            pix_key VARCHAR(120) NOT NULL DEFAULT '',
            discount_amount INTEGER NOT NULL DEFAULT 0,
            doc_kind VARCHAR(12) NOT NULL DEFAULT 'invoice'
        );
        CREATE INDEX IF NOT EXISTS ix_invoices_profile ON invoices(profile_id);
        CREATE TABLE IF NOT EXISTS invoice_items (
            id INTEGER PRIMARY KEY,
            invoice_id INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
            catalog_item_id INTEGER REFERENCES catalog_items(id),
            time_entry_id INTEGER REFERENCES time_entries(id),
            description VARCHAR(240) NOT NULL DEFAULT '',
            kind VARCHAR(12) NOT NULL DEFAULT 'custom',
            qty VARCHAR(30) NOT NULL DEFAULT '1',
            unit_price INTEGER NOT NULL DEFAULT 0,
            tax_code VARCHAR(60) NOT NULL DEFAULT '',
            cnae_code VARCHAR(20) NOT NULL DEFAULT '',
            service_code VARCHAR(40) NOT NULL DEFAULT '',
            lc116_item VARCHAR(20) NOT NULL DEFAULT '',
            nbs_code VARCHAR(20) NOT NULL DEFAULT '',
            iss_rate_bp INTEGER NOT NULL DEFAULT 0,
            ncm VARCHAR(20) NOT NULL DEFAULT '',
            cest VARCHAR(20) NOT NULL DEFAULT '',
            cfop VARCHAR(10) NOT NULL DEFAULT '',
            tax_regime_code VARCHAR(10) NOT NULL DEFAULT '',
            tax_origin VARCHAR(4) NOT NULL DEFAULT '0',
            icms_rate_bp INTEGER NOT NULL DEFAULT 0,
            ipi_rate_bp INTEGER NOT NULL DEFAULT 0,
            pis_rate_bp INTEGER NOT NULL DEFAULT 0,
            cofins_rate_bp INTEGER NOT NULL DEFAULT 0,
            gtin VARCHAR(20) NOT NULL DEFAULT '',
            sku VARCHAR(60) NOT NULL DEFAULT '',
            iss_exigibility VARCHAR(4) NOT NULL DEFAULT '1',
            service_municipality_code VARCHAR(10) NOT NULL DEFAULT '',
            pis_cst VARCHAR(4) NOT NULL DEFAULT '',
            cofins_cst VARCHAR(4) NOT NULL DEFAULT '',
            c_class_trib VARCHAR(10) NOT NULL DEFAULT '',
            ibs_rate_bp INTEGER NOT NULL DEFAULT 0,
            cbs_rate_bp INTEGER NOT NULL DEFAULT 0,
            cst_ibs_cbs VARCHAR(6) NOT NULL DEFAULT '',
            ibs_uf_rate_bp INTEGER NOT NULL DEFAULT 0,
            ibs_mun_rate_bp INTEGER NOT NULL DEFAULT 0,
            ibs_cbs_bc_reduction_bp INTEGER NOT NULL DEFAULT 0,
            ibs_cbs_aliquot_reduction_bp INTEGER NOT NULL DEFAULT 0,
            ibs_cbs_presumed_credit_code VARCHAR(10) NOT NULL DEFAULT '',
            ibs_cbs_presumed_credit_bp INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS time_entries (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            favorecido_id INTEGER REFERENCES favorecidos(id),
            cost_center_id INTEGER,
            description VARCHAR(240) NOT NULL DEFAULT '',
            work_date VARCHAR(10) NOT NULL DEFAULT '',
            hours VARCHAR(30) NOT NULL DEFAULT '0',
            hourly_rate INTEGER NOT NULL DEFAULT 0,
            invoice_id INTEGER REFERENCES invoices(id)
        );
        CREATE INDEX IF NOT EXISTS ix_time_entries_profile ON time_entries(profile_id);
        CREATE TABLE IF NOT EXISTS card_invoices (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            account_id INTEGER NOT NULL REFERENCES accounts(id),
            period_start VARCHAR(10) NOT NULL DEFAULT '',
            period_end VARCHAR(10) NOT NULL DEFAULT '',
            due_date VARCHAR(10) NOT NULL DEFAULT '',
            UNIQUE(account_id, period_end)
        );
        CREATE INDEX IF NOT EXISTS ix_card_invoices_profile ON card_invoices(profile_id);
        CREATE TABLE IF NOT EXISTS investment_assets (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            ticker VARCHAR(24) NOT NULL,
            name VARCHAR(160) NOT NULL DEFAULT '',
            asset_class VARCHAR(16) NOT NULL DEFAULT 'stock',
            indexator VARCHAR(16) NOT NULL DEFAULT 'prefixado',
            contracted_rate VARCHAR(30) NOT NULL DEFAULT '0',
            current_price INTEGER,
            option_type VARCHAR(8) NOT NULL DEFAULT '',
            underlying_ticker VARCHAR(24) NOT NULL DEFAULT '',
            strike_price INTEGER NOT NULL DEFAULT 0,
            expiry_date VARCHAR(10) NOT NULL DEFAULT '',
            active BOOLEAN NOT NULL DEFAULT 1,
            UNIQUE(profile_id, ticker)
        );
        CREATE INDEX IF NOT EXISTS ix_investment_assets_profile ON investment_assets(profile_id);
        CREATE TABLE IF NOT EXISTS investment_events (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            asset_id INTEGER NOT NULL REFERENCES investment_assets(id),
            date VARCHAR(10) NOT NULL DEFAULT '',
            type VARCHAR(12) NOT NULL DEFAULT 'buy',
            qty VARCHAR(30) NOT NULL DEFAULT '0',
            unit_price INTEGER NOT NULL DEFAULT 0,
            amount INTEGER NOT NULL DEFAULT 0,
            external_id VARCHAR(120) NOT NULL DEFAULT '',
            notes TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS ix_investment_events_asset ON investment_events(asset_id);
        CREATE UNIQUE INDEX IF NOT EXISTS uq_investment_events_external_id
            ON investment_events(profile_id, external_id) WHERE external_id <> '';
        CREATE TABLE IF NOT EXISTS budgets (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            year INTEGER NOT NULL,
            month INTEGER NOT NULL,
            category_id INTEGER NOT NULL REFERENCES categories(id),
            planned INTEGER NOT NULL DEFAULT 0,
            UNIQUE(profile_id, year, month, category_id)
        );
        CREATE INDEX IF NOT EXISTS ix_budgets_profile ON budgets(profile_id);
        CREATE TABLE IF NOT EXISTS annual_budgets (
            id INTEGER PRIMARY KEY,
            profile_id INTEGER REFERENCES profiles(id),
            year INTEGER NOT NULL,
            category_id INTEGER NOT NULL REFERENCES categories(id),
            annual_planned INTEGER NOT NULL DEFAULT 0,
            UNIQUE(profile_id, year, category_id)
        );
        CREATE INDEX IF NOT EXISTS ix_annual_budgets_profile ON annual_budgets(profile_id);",
    )?;
    // Bancos antigos (Python < v10) podem não ter as colunas de plataforma.
    // Tabelas que já existem são apenas complementadas: o CREATE TABLE
    // acima não altera tabelas legadas.
    for (col, defn) in [
        ("closing_day", "INTEGER"),
        ("due_day", "INTEGER"),
        ("loan_rate", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("loan_min_payment", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        add_column_if_missing(conn, "accounts", col, defn)?;
    }
    add_column_if_missing(
        conn,
        "transactions",
        "external_id",
        "VARCHAR(120) NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        conn,
        "transactions",
        "updated_at",
        "VARCHAR(19) NOT NULL DEFAULT ''",
    )?;
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS uq_transactions_external_id
            ON transactions(profile_id, account_id, external_id)
            WHERE external_id <> '';",
    )?;
    // Bancos muito antigos (ex.: cópias Python pré-v10) podem não ter as
    // colunas operacionais de transactions/splits usadas nas consultas.
    for (table, col, defn) in [
        (
            "transactions",
            "reconciled_at",
            "VARCHAR(19) NOT NULL DEFAULT ''",
        ),
        (
            "transactions",
            "reconcile_session_id",
            "INTEGER REFERENCES reconcile_sessions(id)",
        ),
        ("transactions", "cost_center_id", "INTEGER"),
        ("transactions", "title_id", "INTEGER"),
        ("splits", "cost_center_id", "INTEGER"),
    ] {
        add_column_if_missing(conn, table, col, defn)?;
    }
    for (col, defn) in [
        ("invoice_id", "INTEGER"),
        ("card_invoice_id", "INTEGER"),
        ("recurrence_id", "VARCHAR(32) NOT NULL DEFAULT ''"),
        ("recurrence_kind", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("recurrence_interval", "VARCHAR(12) NOT NULL DEFAULT ''"),
        ("installment_no", "INTEGER NOT NULL DEFAULT 1"),
        ("installment_total", "INTEGER NOT NULL DEFAULT 1"),
    ] {
        add_column_if_missing(conn, "titles", col, defn)?;
    }
    add_column_if_missing(
        conn,
        "titles",
        "updated_at",
        "VARCHAR(19) NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(conn, "titles", "nfe_key", "VARCHAR(44) NOT NULL DEFAULT ''")?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS ix_titles_recurrence_id ON titles(recurrence_id);
         CREATE INDEX IF NOT EXISTS ix_titles_nfe_key ON titles(profile_id, nfe_key);",
    )?;
    for (col, defn) in [
        ("payment_terms_days", "INTEGER NOT NULL DEFAULT 0"),
        ("credit_limit", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        add_column_if_missing(conn, "favorecidos", col, defn)?;
    }
    add_column_if_missing(
        conn,
        "invoices",
        "doc_kind",
        "VARCHAR(12) NOT NULL DEFAULT 'invoice'",
    )?;
    for (col, defn) in [
        ("option_type", "VARCHAR(8) NOT NULL DEFAULT ''"),
        ("underlying_ticker", "VARCHAR(24) NOT NULL DEFAULT ''"),
        ("strike_price", "INTEGER NOT NULL DEFAULT 0"),
        ("expiry_date", "VARCHAR(10) NOT NULL DEFAULT ''"),
    ] {
        add_column_if_missing(conn, "investment_assets", col, defn)?;
    }
    for (table, col, defn) in [
        (
            "catalog_items",
            "cnae_code",
            "VARCHAR(20) NOT NULL DEFAULT ''",
        ),
        (
            "catalog_items",
            "service_code",
            "VARCHAR(40) NOT NULL DEFAULT ''",
        ),
        (
            "catalog_items",
            "lc116_item",
            "VARCHAR(20) NOT NULL DEFAULT ''",
        ),
        (
            "catalog_items",
            "nbs_code",
            "VARCHAR(20) NOT NULL DEFAULT ''",
        ),
        ("catalog_items", "iss_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        ("catalog_items", "ncm", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("catalog_items", "cest", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("catalog_items", "cfop", "VARCHAR(10) NOT NULL DEFAULT ''"),
        (
            "catalog_items",
            "tax_regime_code",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        (
            "catalog_items",
            "tax_origin",
            "VARCHAR(4) NOT NULL DEFAULT '0'",
        ),
        (
            "catalog_items",
            "icms_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        ("catalog_items", "ipi_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        ("catalog_items", "pis_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        (
            "catalog_items",
            "cofins_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        ("catalog_items", "gtin", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("catalog_items", "sku", "VARCHAR(60) NOT NULL DEFAULT ''"),
        (
            "catalog_items",
            "iss_exigibility",
            "VARCHAR(4) NOT NULL DEFAULT '1'",
        ),
        (
            "catalog_items",
            "service_municipality_code",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        ("catalog_items", "pis_cst", "VARCHAR(4) NOT NULL DEFAULT ''"),
        (
            "catalog_items",
            "cofins_cst",
            "VARCHAR(4) NOT NULL DEFAULT ''",
        ),
        (
            "catalog_items",
            "c_class_trib",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        ("catalog_items", "ibs_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        ("catalog_items", "cbs_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        (
            "catalog_items",
            "cst_ibs_cbs",
            "VARCHAR(6) NOT NULL DEFAULT ''",
        ),
        (
            "catalog_items",
            "ibs_uf_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "catalog_items",
            "ibs_mun_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "catalog_items",
            "ibs_cbs_bc_reduction_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "catalog_items",
            "ibs_cbs_aliquot_reduction_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "catalog_items",
            "ibs_cbs_presumed_credit_code",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        (
            "catalog_items",
            "ibs_cbs_presumed_credit_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "invoice_items",
            "cnae_code",
            "VARCHAR(20) NOT NULL DEFAULT ''",
        ),
        (
            "invoice_items",
            "service_code",
            "VARCHAR(40) NOT NULL DEFAULT ''",
        ),
        (
            "invoice_items",
            "lc116_item",
            "VARCHAR(20) NOT NULL DEFAULT ''",
        ),
        (
            "invoice_items",
            "nbs_code",
            "VARCHAR(20) NOT NULL DEFAULT ''",
        ),
        ("invoice_items", "iss_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        ("invoice_items", "ncm", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("invoice_items", "cest", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("invoice_items", "cfop", "VARCHAR(10) NOT NULL DEFAULT ''"),
        (
            "invoice_items",
            "tax_regime_code",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        (
            "invoice_items",
            "tax_origin",
            "VARCHAR(4) NOT NULL DEFAULT '0'",
        ),
        (
            "invoice_items",
            "icms_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        ("invoice_items", "ipi_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        ("invoice_items", "pis_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        (
            "invoice_items",
            "cofins_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        ("invoice_items", "gtin", "VARCHAR(20) NOT NULL DEFAULT ''"),
        ("invoice_items", "sku", "VARCHAR(60) NOT NULL DEFAULT ''"),
        (
            "invoice_items",
            "iss_exigibility",
            "VARCHAR(4) NOT NULL DEFAULT '1'",
        ),
        (
            "invoice_items",
            "service_municipality_code",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        ("invoice_items", "pis_cst", "VARCHAR(4) NOT NULL DEFAULT ''"),
        (
            "invoice_items",
            "cofins_cst",
            "VARCHAR(4) NOT NULL DEFAULT ''",
        ),
        (
            "invoice_items",
            "c_class_trib",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        ("invoice_items", "ibs_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        ("invoice_items", "cbs_rate_bp", "INTEGER NOT NULL DEFAULT 0"),
        (
            "invoice_items",
            "cst_ibs_cbs",
            "VARCHAR(6) NOT NULL DEFAULT ''",
        ),
        (
            "invoice_items",
            "ibs_uf_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "invoice_items",
            "ibs_mun_rate_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "invoice_items",
            "ibs_cbs_bc_reduction_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "invoice_items",
            "ibs_cbs_aliquot_reduction_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "invoice_items",
            "ibs_cbs_presumed_credit_code",
            "VARCHAR(10) NOT NULL DEFAULT ''",
        ),
        (
            "invoice_items",
            "ibs_cbs_presumed_credit_bp",
            "INTEGER NOT NULL DEFAULT 0",
        ),
    ] {
        add_column_if_missing(conn, table, col, defn)?;
    }
    conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
    Ok(())
}

fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> DbResult<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for name in rows {
        if name? == column {
            return Ok(());
        }
    }
    conn.execute(
        &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
        [],
    )?;
    Ok(())
}
