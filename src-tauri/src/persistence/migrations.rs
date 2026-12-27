use rusqlite::{Connection, TransactionBehavior};
use std::error::Error;

pub(super) const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_initial.sql"),
    include_str!("../../migrations/0002_accounts_categories.sql"),
    include_str!("../../migrations/0003_transactions.sql"),
    include_str!("../../migrations/0004_budgets.sql"),
    include_str!("../../migrations/0005_recurrences_goals.sql"),
    include_str!("../../migrations/0006_imports.sql"),
    include_str!("../../migrations/0007_financial_metadata.sql"),
    include_str!("../../migrations/0008_credit_cards.sql"),
    include_str!("../../migrations/0009_card_purchases.sql"),
    include_str!("../../migrations/0010_invoice_events.sql"),
    include_str!("../../migrations/0011_transaction_search.sql"),
    include_str!("../../migrations/0012_attachments.sql"),
    include_str!("../../migrations/0013_planning_class.sql"),
    include_str!("../../migrations/0014_card_imports.sql"),
    include_str!("../../migrations/0015_auth_profiles.sql"),
    include_str!("../../migrations/0016_profile_scope.sql"),
    include_str!("../../migrations/0017_profile_scope_constraints.sql"),
    include_str!("../../migrations/0018_erp.sql"),
    include_str!("../../migrations/0019_company_mei.sql"),
    include_str!("../../migrations/0020_erp_stock_precision_and_nfe_imports.sql"),
    include_str!("../../migrations/0021_identity_uniqueness.sql"),
    include_str!("../../migrations/0022_nfe_partner.sql"),
    include_str!("../../migrations/0023_card_invoice_payment_transactions.sql"),
];

// Bancos criados em checkouts com CRLF gravam `schema_migrations.source` com
// finais de linha Windows, enquanto o código embutido usa LF após normalização
// do Git. A comparação de histórico ignora apenas essa diferença de quebra de
// linha; qualquer alteração real de SQL continua sendo rejeitada.
fn normalize_line_endings(source: &str) -> String {
    source.replace("\r\n", "\n")
}

pub(super) fn migrate(
    connection: &mut Connection,
    migrations: &[&str],
) -> Result<(), Box<dyn Error>> {
    // A falha em qualquer migração reverte o lote inteiro, incluindo seu histórico.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY CHECK (version > 0),
            source TEXT NOT NULL,
            applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
        ) STRICT;",
    )?;
    let applied = {
        let mut statement = transaction
            .prepare("SELECT version, source FROM schema_migrations ORDER BY version")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    for (index, (version, source)) in applied.iter().enumerate() {
        let matches = migrations.get(index).is_some_and(|expected| {
            normalize_line_endings(expected) == normalize_line_endings(source)
        });
        if *version != i64::try_from(index + 1)? || !matches {
            return Err("Histórico de migrações incompatível. Use a versão correta da aplicação; não edite migrações já aplicadas.".into());
        }
    }
    // Migrações normais rodam dentro da transação. Migrações marcadas com
    // `-- money26:fk_off_rebuild` precisam de foreign_keys desligadas (SQLite
    // só permite fora de transação); elas rodam isoladas com checagem final.
    let mut tx = transaction;
    let mut idx = applied.len();
    while idx < migrations.len() {
        let source = migrations[idx];
        if source.starts_with("-- money26:fk_off_rebuild") {
            tx.commit()?;
            connection.execute_batch("PRAGMA foreign_keys=OFF;")?;
            let result: Result<(), Box<dyn Error>> = (|| {
                let rebuild =
                    connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
                rebuild.execute_batch(source)?;
                rebuild.execute(
                    "INSERT INTO schema_migrations (version, source) VALUES (?1, ?2)",
                    rusqlite::params![i64::try_from(idx + 1)?, source],
                )?;
                rebuild.commit()?;
                Ok(())
            })();
            if let Err(e) = result {
                let _ = connection.execute_batch("PRAGMA foreign_keys=ON;");
                return Err(e);
            }
            let fk: Vec<String> = {
                let mut stmt = connection.prepare("PRAGMA foreign_key_check")?;
                let rows = stmt.query_map([], |r| {
                    Ok(format!(
                        "{}:{}",
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?
                    ))
                })?;
                rows.collect::<Result<_, _>>()?
            };
            connection.execute_batch("PRAGMA foreign_keys=ON;")?;
            if !fk.is_empty() {
                return Err(format!(
                    "Migração {} quebrou integridade referencial: {}",
                    idx + 1,
                    fk.join(", ")
                )
                .into());
            }
            tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        } else {
            tx.execute_batch(source)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, source) VALUES (?1, ?2)",
                rusqlite::params![i64::try_from(idx + 1)?, source],
            )?;
        }
        idx += 1;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_enforces_case_insensitive_identity_uniqueness() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, MIGRATIONS).unwrap();
        assert!(connection
            .execute_batch(
                "INSERT INTO accounts(name,type) VALUES('Principal','checking'); INSERT INTO accounts(name,type) VALUES('PRINCIPAL','wallet');"
            )
            .is_err());
        assert!(connection
            .execute_batch(
                "INSERT INTO categories(name,type) VALUES('Categoria Nova','expense'); INSERT INTO categories(name,type) VALUES('categoria nova','expense');"
            )
            .is_err());
    }

    #[test]
    fn failed_migration_rolls_back_schema_and_history() {
        let mut connection = Connection::open_in_memory().unwrap();
        let mut broken = MIGRATIONS.to_vec();
        broken.push("CREATE TABLE temporary_table (id INTEGER); INVALID SQL;");
        assert!(migrate(&mut connection, &broken).is_err());
        // A migração quebrada não deve ser registrada. Migrações marcadas com
        // `fk_off_rebuild` são confirmadas isoladamente (barreira transacional);
        // as migrações normais seguintes rodam no lote seguinte e são revertidas
        // junto com a migração quebrada.
        let last_rebuild = MIGRATIONS
            .iter()
            .rposition(|m| m.starts_with("-- money26:fk_off_rebuild"))
            .map(|index| index + 1)
            .unwrap_or(0);
        let applied: i64 = connection
            .query_row("SELECT count(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(applied, last_rebuild as i64);
        let probe: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='temporary_table'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(probe, 0);
        // Reaplicar o conjunto oficial não deve duplicar nem falhar.
        migrate(&mut connection, MIGRATIONS).unwrap();
    }

    #[test]
    fn line_ending_normalization_in_applied_history_does_not_block_opening() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, MIGRATIONS).unwrap();
        // Banco gravado com LF e código embutido com CRLF (ou o contrário).
        connection
            .execute(
                "UPDATE schema_migrations SET source = replace(source, char(13) || char(10), char(10)) WHERE version <= 17",
                [],
            )
            .unwrap();
        migrate(&mut connection, MIGRATIONS).unwrap();
        let lf_source = MIGRATIONS[14].replace("\r\n", "\n");
        let mut normalized = MIGRATIONS.to_vec();
        normalized[14] = &lf_source;
        connection
            .execute(
                "UPDATE schema_migrations SET source = replace(source, char(10), char(13) || char(10)) WHERE version = 15",
                [],
            )
            .unwrap();
        migrate(&mut connection, &normalized).unwrap();
        let mut edited = normalized.clone();
        edited[0] = "SELECT 1;";
        assert!(migrate(&mut connection, &edited).is_err());
    }

    #[test]
    fn invoice_payment_migration_preserves_legacy_data_search_and_constraints() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..22]).unwrap();
        connection
            .execute_batch(
                "INSERT INTO accounts(id,name,type,initial_balance) VALUES(1,'A','checking',1000),(2,'B','savings',0);\
                 INSERT INTO credit_cards(id,name,institution,credit_limit,closing_day,due_day) VALUES(1,'Cartão','Banco',1000,31,10);\
                 INSERT INTO card_invoices(id,card_id,month,closing_day,due_day,closing_date,due_date) VALUES(1,1,'2026-09',31,10,'2026-09-30','2026-10-10');\
                 INSERT INTO transactions(description,amount,type,date,account_id,destination_account_id,status) VALUES('Preservada',55,'transfer','2026-09-11',1,2,'posted');",
            )
            .unwrap();
        migrate(&mut connection, MIGRATIONS).unwrap();
        let (description, destination_invoice): (String, Option<i64>) = connection
            .query_row(
                "SELECT description,destination_invoice_id FROM transactions WHERE id=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(description, "Preservada");
        assert_eq!(destination_invoice, None);
        let matches: i64 = connection
            .query_row(
                "SELECT count(*) FROM transaction_search WHERE transaction_search MATCH 'Preservada'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(matches, 1);
        connection
            .execute(
                "INSERT INTO transactions(description,amount,type,date,account_id,destination_invoice_id,status) VALUES('Pagamento',100,'transfer','2026-09-12',1,1,'posted')",
                [],
            )
            .unwrap();
        assert!(connection
            .execute(
                "INSERT INTO transactions(description,amount,type,date,account_id,destination_account_id,destination_invoice_id,status) VALUES('Dois destinos',100,'transfer','2026-09-12',1,2,1,'posted')",
                [],
            )
            .is_err());
        assert!(connection
            .execute(
                "INSERT INTO transactions(description,amount,type,date,account_id,destination_invoice_id,status) VALUES('Despesa',100,'expense','2026-09-12',1,1,'posted')",
                [],
            )
            .is_err());
        assert!(!connection
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap());
    }

    #[test]
    fn upgrades_preserve_data_and_reject_modified_or_newer_history() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, MIGRATIONS).unwrap();
        connection
            .execute("UPDATE app_settings SET locale = 'en-US'", [])
            .unwrap();
        let mut upgraded = MIGRATIONS.to_vec();
        upgraded.push("CREATE TABLE upgrade_probe (id INTEGER) STRICT;");
        migrate(&mut connection, &upgraded).unwrap();
        assert_eq!(
            connection
                .query_row("SELECT locale FROM app_settings", [], |row| row
                    .get::<_, String>(0))
                .unwrap(),
            "en-US"
        );
        assert!(migrate(&mut connection, MIGRATIONS).is_err());
        let mut modified = upgraded.clone();
        modified[0] = "SELECT 1";
        assert!(migrate(&mut connection, &modified).is_err());
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM schema_migrations", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            MIGRATIONS.len() as i64 + 1
        );
    }
}
