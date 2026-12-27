use super::{
    metadata::{self, Details},
    transactions::Movement,
    Database,
};
use crate::domain::import::{
    parse_csv, parse_ofx, parse_pasted_text_with_year, parse_qif, CsvOptions, MAX_ROWS,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportRow {
    pub line: usize,
    pub source_account_id: i64,
    pub movement: Movement,
    pub external_id: Option<String>,
    pub raw_amount: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewedRow {
    pub row: ImportRow,
    pub error: Option<String>,
    pub duplicate: bool,
    pub already_imported: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub currency: String,
    pub source: String,
    pub rows: Vec<ReviewedRow>,
}
#[derive(Serialize)]
pub struct ImportResult {
    pub imported: usize,
    pub repeated: bool,
}

pub(super) fn local_year(connection: &rusqlite::Connection) -> Result<i32, String> {
    connection
        .query_row(
            "SELECT CAST(strftime('%Y','now','localtime') AS INTEGER)",
            [],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())
}

fn fingerprint(m: &Movement) -> (i64, String, i64, String, String, Option<i64>, Option<i64>) {
    (
        m.account_id,
        m.date.clone(),
        m.amount,
        m.kind.clone(),
        m.description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
        m.destination_account_id,
        m.destination_invoice_id,
    )
}
impl Database {
    pub fn prepare_import(
        &self,
        content: String,
        format: String,
        options: Option<CsvOptions>,
        account_id: i64,
    ) -> Result<ImportPreview, String> {
        let file = match format.as_str() {
            "csv" => parse_csv(&content, &options.ok_or("Configure as colunas do CSV.")?)?,
            "ofx" => parse_ofx(&content)?,
            "qif" => parse_qif(&content)?,
            "text" | "txt" | "pasted" => {
                parse_pasted_text_with_year(&content, local_year(&self.connection)?)?
            }
            _ => return Err("Use CSV, OFX, QIF ou texto colado.".into()),
        };
        if file.card_statement {
            return Err("OFX de cartão (ou fatura de cartão) deve ser revisado em Compras no cartão; não gera despesas bancárias automaticamente.".into());
        }
        if file.rows.iter().any(|r| {
            ["card", "invoice", "installments"]
                .iter()
                .any(|key| r.metadata.get(*key).is_some_and(|v| !v.is_empty()))
        }) {
            return Err("Este arquivo contém dados de cartão, fatura ou parcelas. Use a importação de compras no cartão para evitar lançar uma despesa bancária indevida.".into());
        }
        let profile_id = self.active_profile_id()?;
        let currency = self.settings()?.currency;
        if file.currency.as_ref().is_some_and(|c| c != &currency) {
            return Err(format!("A moeda do OFX ({}) difere da moeda da aplicação ({currency}). Não há conversão automática.",file.currency.unwrap()));
        }
        let rows = file
            .rows
            .into_iter()
            .map(|r| {
                let incoming_transfer = r.external_id.is_some()
                    && r.kind == "transfer"
                    && !r.raw_amount.trim().starts_with('-');
                let get = |key: &str| r.metadata.get(key).filter(|v| !v.is_empty()).cloned();
                let method = get("method");
                let method_id = if let Some(value) = &method {
                    let key = metadata::name(value)?.to_lowercase();
                    Some(self.connection.query_row("SELECT id FROM financial_metadata WHERE profile_id=?1 AND kind='method' AND name_key=?2 AND active=1", params![profile_id, &key], |r| r.get(0)).optional().map_err(|e| e.to_string())?.unwrap_or(-1))
                } else { None };
                let channel = get("channel").map(|v| match v.to_lowercase().as_str() { "presencial" | "in_person" => "in_person".into(), "online" => "online".into(), _ => v });
                let details = (!r.metadata.is_empty()).then(|| Details { method_id, method_name: method, merchant: get("merchant"), intermediary: get("intermediary"), channel });
                Ok(ImportRow {
                    line: r.line,
                    source_account_id: account_id,
                    movement: Movement {
                        details,
                        id: None,
                        description: r.description,
                        amount: r.amount,
                        kind: r.kind,
                        date: r.date,
                        account_id: if incoming_transfer { 0 } else { account_id },
                        destination_account_id: incoming_transfer.then_some(account_id),
                        destination_invoice_id: None,
                        category_id: None,
                        status: "posted".into(),
                        notes: r.notes,
                    },
                    external_id: r.external_id,
                    raw_amount: r.raw_amount,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(ImportPreview {
            rows: self.review_import(rows, currency.clone())?,
            currency,
            source: file.source,
        })
    }
    pub fn review_import(
        &self,
        rows: Vec<ImportRow>,
        currency: String,
    ) -> Result<Vec<ReviewedRow>, String> {
        if rows.is_empty() || rows.len() > MAX_ROWS {
            return Err("Selecione de 1 a 2000 registros.".into());
        }
        if self.settings()?.currency != currency {
            return Err("A moeda mudou. Gere uma nova pré-visualização.".into());
        }
        let profile_id = self.active_profile_id()?;
        let accounts = self.list_accounts()?;
        let categories = self.list_categories()?;
        let mut seen = HashSet::new();
        let mut ids = HashSet::new();
        // Query only candidates for each fingerprint; do not materialize the ledger or notes.
        let mut candidates = self.connection.prepare_cached("SELECT description FROM transactions WHERE profile_id=?1 AND account_id=?2 AND date=?3 AND amount=?4 AND type=?5 AND destination_account_id IS ?6 AND destination_invoice_id IS ?7").map_err(|e| e.to_string())?;
        let mut external = self.connection.prepare_cached("SELECT EXISTS(SELECT 1 FROM import_entries WHERE profile_id=?1 AND account_id=?2 AND external_id=?3)").map_err(|e| e.to_string())?;
        let mut result = Vec::new();
        for mut row in rows {
            let error = if !accounts
                .iter()
                .any(|a| a.id == row.source_account_id && a.active)
            {
                Some("Conta do extrato inválida ou arquivada.".into())
            } else if row.movement.id.is_some() {
                Some("Importação não pode editar uma transação existente.".into())
            } else if row
                .external_id
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 2048)
                || row.raw_amount.len() > 1000
            {
                Some("Metadados da importação inválidos.".into())
            } else {
                self.validate_movement_with_catalog(&mut row.movement, &accounts, &categories)
                    .and_then(|_| {
                        row.movement.details.as_ref().map_or(Ok(()), |d| {
                            metadata::validate_new_details_in(&self.connection, profile_id, d)
                        })
                    })
                    .err()
            };
            let key = fingerprint(&row.movement);
            let mut duplicate = !seen.insert(key.clone());
            if !duplicate {
                let descriptions = candidates
                    .query_map(
                        params![profile_id, key.0, key.1, key.2, key.3, key.5, key.6],
                        |r| r.get::<_, String>(0),
                    )
                    .map_err(|e| e.to_string())?;
                for description in descriptions {
                    let normalized = description
                        .map_err(|e| e.to_string())?
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase();
                    if normalized == key.4 {
                        duplicate = true;
                        break;
                    }
                }
            }
            let already_imported = if let Some(id) = &row.external_id {
                !ids.insert((row.source_account_id, id.clone()))
                    || external
                        .query_row(params![profile_id, row.source_account_id, id], |r| {
                            r.get::<_, bool>(0)
                        })
                        .map_err(|e| e.to_string())?
            } else {
                false
            };
            result.push(ReviewedRow {
                row,
                error,
                duplicate,
                already_imported,
            });
        }
        Ok(result)
    }
    pub fn commit_import(
        &mut self,
        request_id: String,
        rows: Vec<ImportRow>,
        currency: String,
        allow_duplicates: bool,
    ) -> Result<ImportResult, String> {
        if !(16..=100).contains(&request_id.len())
            || !request_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("Identificador de confirmação inválido.".into());
        }
        let bytes =
            serde_json::to_vec(&(&rows, &currency, allow_duplicates)).map_err(|e| e.to_string())?;
        if bytes.len() > 8_000_000 {
            return Err("Lote de importação muito grande.".into());
        }
        let hash = format!("{:x}", Sha256::digest(bytes));
        let profile_id = self.active_profile_id()?;
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let previous: Option<(String, i64)> = tx
            .query_row(
                "SELECT payload_hash,imported_count FROM import_batches WHERE request_id=?1 AND profile_id=?2",
                params![&request_id, profile_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((saved, count)) = previous {
            if saved != hash {
                return Err(
                    "Esta confirmação já foi usada com outro conteúdo. Gere uma nova revisão."
                        .into(),
                );
            }
            return Ok(ImportResult {
                imported: usize::try_from(count).map_err(|_| "Contagem de importação inválida.")?,
                repeated: true,
            });
        }
        let reviewed = self.review_import(rows, currency)?;
        for row in &reviewed {
            if let Some(e) = &row.error {
                return Err(format!("Registro {}: {e}", row.row.line));
            }
            if row.already_imported {
                return Err(format!(
                    "Registro {}: FITID já importado ou repetido no lote. Exclua-o da seleção.",
                    row.row.line
                ));
            }
            if row.duplicate && !allow_duplicates {
                return Err("Há possíveis duplicatas. Revise novamente ou confirme explicitamente sua inclusão.".into());
            }
        }
        tx.execute(
            "INSERT INTO import_batches(request_id,payload_hash,imported_count,profile_id) VALUES(?1,?2,?3,?4)",
            params![request_id, hash, reviewed.len() as i64, profile_id],
        )
        .map_err(|e| e.to_string())?;
        for row in &reviewed {
            let m = &row.row.movement;
            tx.execute("INSERT INTO transactions(profile_id,description,amount,type,date,account_id,destination_account_id,category_id,status,notes,destination_invoice_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",params![profile_id,m.description,m.amount,m.kind,m.date,m.account_id,m.destination_account_id,m.category_id,m.status,m.notes,m.destination_invoice_id]).map_err(|e|e.to_string())?;
            let id = tx.last_insert_rowid();
            if let Some(details) = &m.details {
                metadata::write_details_in(&tx, profile_id, id, details)?;
            }
            tx.execute("INSERT INTO import_entries(batch_id,account_id,external_id,transaction_id,profile_id) VALUES(?1,?2,?3,?4,?5)",params![request_id,row.row.source_account_id,row.row.external_id,id,profile_id]).map_err(|e|e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(ImportResult {
            imported: reviewed.len(),
            repeated: false,
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod profile_scope_tests {
    use super::*;
    use crate::domain::AccountInput;
    use crate::persistence::auth::ProfileInput;

    fn row(account_id: i64, description: &str, external_id: &str) -> ImportRow {
        ImportRow {
            line: 1,
            source_account_id: account_id,
            movement: Movement {
                id: None,
                description: description.into(),
                amount: 1_000,
                kind: "expense".into(),
                date: "2026-10-01".into(),
                account_id,
                destination_account_id: None,
                destination_invoice_id: None,
                category_id: None,
                status: "posted".into(),
                notes: None,
                details: None,
            },
            external_id: Some(external_id.into()),
            raw_amount: "-10,00".into(),
        }
    }

    #[test]
    fn import_batches_entries_and_duplicates_are_scoped_by_profile() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("db.sqlite")).unwrap();
        db.save_account(AccountInput {
            id: None,
            name: "Pessoal".into(),
            kind: "checking".into(),
            initial_balance: 10_000,
        })
        .unwrap();
        let personal_account = db.list_accounts().unwrap()[0].id;
        let personal_profile = db.list_profiles().unwrap()[0].id;
        let result = db
            .commit_import(
                "import-pessoal-00001".into(),
                vec![row(personal_account, "Compra Pessoal", "FITID-P1")],
                "BRL".into(),
                false,
            )
            .unwrap();
        assert_eq!(result.imported, 1);

        let business = db
            .create_profile(ProfileInput {
                name: "Empresa".into(),
                kind: "business".into(),
            })
            .unwrap();
        db.set_active_profile(business.id).unwrap();
        db.save_account(AccountInput {
            id: None,
            name: "Empresa".into(),
            kind: "checking".into(),
            initial_balance: 0,
        })
        .unwrap();
        let business_account = db.list_accounts().unwrap()[0].id;

        // Mesma descrição/valor/data e mesmo FITID do outro perfil não são duplicatas aqui.
        let reviewed = db
            .review_import(
                vec![row(business_account, "Compra Pessoal", "FITID-P1")],
                "BRL".into(),
            )
            .unwrap();
        assert_eq!(reviewed.len(), 1);
        assert!(reviewed[0].error.is_none());
        assert!(!reviewed[0].duplicate);
        assert!(!reviewed[0].already_imported);

        let result = db
            .commit_import(
                "import-empresa-00001".into(),
                vec![row(business_account, "Compra Pessoal", "FITID-P1")],
                "BRL".into(),
                false,
            )
            .unwrap();
        assert_eq!(result.imported, 1);
        assert_eq!(db.list_transactions().unwrap().len(), 1);
        for table in ["transactions", "import_batches", "import_entries"] {
            let (p1, p2): (i64, i64) = db
                .connection
                .query_row(
                    &format!("SELECT sum(profile_id=1),sum(profile_id=?) FROM {table}",),
                    [business.id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!((p1, p2), (1, 1), "tabela {table}");
        }

        // Repetir a confirmação no perfil ativo continua idempotente.
        let repeated = db
            .commit_import(
                "import-empresa-00001".into(),
                vec![row(business_account, "Compra Pessoal", "FITID-P1")],
                "BRL".into(),
                false,
            )
            .unwrap();
        assert!(repeated.repeated);

        db.set_active_profile(personal_profile).unwrap();
        assert_eq!(db.list_transactions().unwrap().len(), 1);
        assert_eq!(
            db.list_transactions().unwrap()[0].account_id,
            personal_account
        );
    }
}
