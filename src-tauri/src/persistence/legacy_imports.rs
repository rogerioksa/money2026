//! Importação de extratos do Money 2026 legado: dedup por
//! `(data, valor assinado, descrição)` e vínculo automático de categoria pelo
//! histórico da descrição.

use super::{catalog, transactions::Movement, Database};
use crate::domain::legacy_import::{parse_statement_with_options, StatementImportOptions};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatementTransaction {
    pub date: String,
    pub amount: i64, // centavos assinados do ponto de vista da conta
    pub description: String,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub raw_category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementPreview {
    pub count: usize,
    pub skipped: usize,
    pub transactions: Vec<StatementTransaction>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementCommitResult {
    pub imported: usize,
    pub skipped: usize,
}

type StatementKey = (String, i64, String);

fn norm_description(value: &str) -> String {
    value.trim().to_uppercase()
}

fn key(date: &str, amount: i64, description: &str) -> StatementKey {
    (date.to_owned(), amount, norm_description(description))
}

fn account_exists(
    connection: &Connection,
    profile_id: i64,
    account_id: i64,
) -> Result<bool, String> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?1 AND profile_id=?2)",
            params![account_id, profile_id],
            |r| r.get::<_, bool>(0),
        )
        .map_err(|e| e.to_string())
}

fn existing_keys(
    connection: &Connection,
    profile_id: i64,
    account_id: i64,
) -> Result<HashSet<StatementKey>, String> {
    let mut query = connection
        .prepare_cached(
            "SELECT date,amount,type,description FROM transactions WHERE profile_id=?1 AND account_id=?2",
        )
        .map_err(|e| e.to_string())?;
    let rows = query
        .query_map(params![profile_id, account_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut keys = HashSet::new();
    for row in rows {
        let (date, amount, kind, description) = row.map_err(|e| e.to_string())?;
        // No banco Tauri o valor é positivo e o sinal está em `type`;
        // a chave do legado usa o valor assinado da conta.
        let signed = if kind == "income" { amount } else { -amount };
        keys.insert(key(&date, signed, &description));
    }
    Ok(keys)
}

/// Vínculo automático do legado (`Repository.suggest_link`): categoria mais
/// frequente entre os lançamentos com a mesma descrição, restringida às
/// categorias ativas do mesmo tipo do lançamento.
fn suggest_category(
    connection: &Connection,
    profile_id: i64,
    description: &str,
    kind: &str,
) -> Result<Option<i64>, String> {
    let needle = norm_description(description);
    let mut query = connection
        .prepare_cached(
            "SELECT description,category_id FROM transactions WHERE profile_id=?1 AND category_id IS NOT NULL",
        )
        .map_err(|e| e.to_string())?;
    let rows = query
        .query_map([profile_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut counts = HashMap::<i64, usize>::new();
    for row in rows {
        let (existing_description, category_id) = row.map_err(|e| e.to_string())?;
        if norm_description(&existing_description) == needle {
            *counts.entry(category_id).or_default() += 1;
        }
    }
    let categories = catalog::categories(connection, profile_id)?;
    let mut best: Option<(usize, i64)> = None;
    for (category_id, count) in counts {
        if categories
            .iter()
            .find(|c| c.id == category_id)
            .is_some_and(|c| c.active && c.kind == kind)
        {
            let candidate = (count, category_id);
            if best.is_none_or(|current| candidate > current) {
                best = Some(candidate);
            }
        }
    }
    Ok(best.map(|(_, id)| id))
}

impl Database {
    pub fn preview_statement(
        &self,
        content: String,
        filename: String,
        account_id: Option<i64>,
    ) -> Result<StatementPreview, String> {
        self.preview_statement_with_options(content, filename, account_id, None)
    }

    pub fn preview_statement_with_options(
        &self,
        content: String,
        filename: String,
        account_id: Option<i64>,
        options: Option<StatementImportOptions>,
    ) -> Result<StatementPreview, String> {
        if content.trim().is_empty() {
            return Err("conteúdo vazio".into());
        }
        let parsed = parse_statement_with_options(
            &content,
            &filename,
            options
                .as_ref()
                .unwrap_or(&StatementImportOptions::default()),
        )?;
        let profile_id = self.active_profile_id()?;
        let existing = match account_id {
            Some(id) => {
                if !account_exists(&self.connection, profile_id, id)? {
                    return Err("Conta não encontrada.".into());
                }
                existing_keys(&self.connection, profile_id, id)?
            }
            None => HashSet::new(),
        };
        let mut skipped = 0;
        let mut transactions = Vec::new();
        for item in parsed {
            if account_id.is_some()
                && existing.contains(&key(&item.date, item.amount, &item.description))
            {
                skipped += 1;
                continue;
            }
            transactions.push(StatementTransaction {
                date: item.date,
                amount: item.amount,
                description: norm_description(&item.description),
                external_id: item.external_id,
                raw_category: item.raw_category,
                category_id: None,
            });
        }
        Ok(StatementPreview {
            count: transactions.len(),
            skipped,
            transactions,
        })
    }

    pub fn commit_statement(
        &mut self,
        account_id: i64,
        transactions: Vec<StatementTransaction>,
    ) -> Result<StatementCommitResult, String> {
        if transactions.is_empty() {
            return Err("nenhuma transação para importar".into());
        }
        let profile_id = self.active_profile_id()?;
        if !account_exists(&self.connection, profile_id, account_id)? {
            return Err("Conta não encontrada.".into());
        }
        let accounts = catalog::accounts(&self.connection, profile_id)?;
        let categories = catalog::categories(&self.connection, profile_id)?;
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let mut existing = existing_keys(&tx, profile_id, account_id)?;
        let mut imported = 0;
        let mut skipped = 0;
        for item in transactions {
            let k = key(&item.date, item.amount, &item.description);
            if existing.contains(&k) {
                skipped += 1;
                continue;
            }
            if item.amount == 0 {
                return Err("O valor deve ser diferente de zero.".into());
            }
            let kind = if item.amount > 0 { "income" } else { "expense" };
            let description = norm_description(&item.description);
            let category_id = match item.category_id {
                Some(id) => Some(id),
                None => suggest_category(&tx, profile_id, &description, kind)?,
            };
            let mut movement = Movement {
                id: None,
                description,
                amount: item.amount.abs(),
                kind: kind.into(),
                date: item.date,
                account_id,
                destination_account_id: None,
                destination_invoice_id: None,
                category_id,
                status: "posted".into(),
                notes: None,
                details: None,
            };
            Database::validate_movement_in(&tx, profile_id, &mut movement, &accounts, &categories)?;
            tx.execute(
                "INSERT INTO transactions(profile_id,description,amount,type,date,account_id,destination_account_id,category_id,status,notes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    profile_id,
                    movement.description,
                    movement.amount,
                    movement.kind,
                    movement.date,
                    movement.account_id,
                    movement.destination_account_id,
                    movement.category_id,
                    movement.status,
                    movement.notes
                ],
            )
            .map_err(|e| e.to_string())?;
            existing.insert(k);
            imported += 1;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(StatementCommitResult { imported, skipped })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::AccountInput;
    use crate::persistence::catalog;

    fn setup() -> (tempfile::TempDir, Database, i64) {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("db.sqlite")).unwrap();
        db.save_account(AccountInput {
            id: None,
            name: "Banco".into(),
            kind: "checking".into(),
            initial_balance: 0,
        })
        .unwrap();
        let account_id = db.list_accounts().unwrap()[0].id;
        (dir, db, account_id)
    }

    fn statement(date: &str, amount: i64, description: &str) -> StatementTransaction {
        StatementTransaction {
            date: date.into(),
            amount,
            description: description.into(),
            external_id: String::new(),
            raw_category: String::new(),
            category_id: None,
        }
    }

    #[test]
    fn preview_and_commit_follow_legacy_dedup_and_auto_link() {
        let (_dir, mut db, account_id) = setup();
        let profile_id = db.active_profile_id().unwrap();
        let category_id = db
            .save_category(crate::domain::CategoryInput {
                id: None,
                name: "Mercado".into(),
                kind: "expense".into(),
                icon: "bag".into(),
                parent_id: None,
            })
            .unwrap()[0]
            .id;
        db.write_transaction(Movement {
            id: None,
            description: "SUPERMERCADO".into(),
            amount: 1000,
            kind: "expense".into(),
            date: "2026-01-01".into(),
            account_id,
            destination_account_id: None,
            destination_invoice_id: None,
            category_id: Some(category_id),
            status: "posted".into(),
            notes: None,
            details: None,
        })
        .unwrap();

        let content = "22/10/2026 Supermercado-R$ 10,00 R$ 90,00\n23/10/2026 Pix recebido R$ 50,00 R$ 140,00\n";
        let preview = db
            .preview_statement(content.into(), "extrato.txt".into(), Some(account_id))
            .unwrap();
        assert_eq!(preview.count, 2);
        assert_eq!(preview.skipped, 0);
        assert_eq!(preview.transactions[0].amount, -1000);
        assert_eq!(preview.transactions[1].amount, 5000);

        let result = db
            .commit_statement(account_id, preview.transactions.clone())
            .unwrap();
        assert_eq!((result.imported, result.skipped), (2, 0));
        let txns = db.list_transactions().unwrap();
        assert_eq!(txns.len(), 3);
        let imported = txns.iter().find(|t| t.date == "2026-10-22").unwrap();
        assert_eq!(imported.category_id, Some(category_id));
        assert_eq!(imported.amount, 1000);
        assert_eq!(imported.kind, "expense");
        let income = txns.iter().find(|t| t.date == "2026-10-23").unwrap();
        assert_eq!(income.kind, "income");
        assert_eq!(income.category_id, None);

        // Reimportar não duplica e dedup dentro do próprio lote.
        let result = db
            .commit_statement(
                account_id,
                vec![
                    statement("2026-10-22", -1000, "SUPERMERCADO"),
                    statement("2026-10-24", -2000, "PADARIA"),
                    statement("2026-10-24", -2000, "padaria"),
                ],
            )
            .unwrap();
        assert_eq!((result.imported, result.skipped), (1, 2));
        assert_eq!(db.list_transactions().unwrap().len(), 4);
        assert!(catalog::categories(&db.connection, profile_id)
            .unwrap()
            .iter()
            .any(|c| c.id == category_id));
    }

    #[test]
    fn preview_statement_accepts_text_format_options() {
        let (_dir, db, account_id) = setup();
        let preview = db
            .preview_statement_with_options(
                "Data;Descrição;Valor\n15/03/2026;Padaria;-25,90\n".into(),
                "extrato-colado.txt".into(),
                Some(account_id),
                Some(StatementImportOptions {
                    format: "text".into(),
                    delimiter: ";".into(),
                    date_format: "DD/MM/AAAA".into(),
                    decimal: ",".into(),
                    ..Default::default()
                }),
            )
            .unwrap();
        assert_eq!(preview.count, 1);
        assert_eq!(preview.transactions[0].date, "2026-03-15");
        assert_eq!(preview.transactions[0].amount, -2590);
        assert_eq!(preview.transactions[0].description, "PADARIA");
    }

    #[test]
    fn rejects_zero_amount_and_unknown_account() {
        let (_dir, mut db, account_id) = setup();
        assert!(db
            .commit_statement(999, vec![statement("2026-10-22", -1000, "X")])
            .is_err());
        assert!(db
            .commit_statement(account_id, vec![statement("2026-10-22", 0, "X")])
            .is_err());
        assert!(db
            .preview_statement("nada".into(), "x.txt".into(), Some(account_id))
            .is_err());
        assert!(db
            .preview_statement("".into(), "x.txt".into(), None)
            .is_err());
    }
}
