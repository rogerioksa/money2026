use super::Database;
use crate::domain::validate_id;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};

fn storage_error(error: rusqlite::Error) -> String {
    format!("Não foi possível acessar o banco local: {error}")
}

fn ensure_business(db: &Database) -> Result<i64, String> {
    let profile_id = db.active_profile_id()?;
    let kind: String = db
        .connection
        .query_row(
            "SELECT kind FROM profiles WHERE id = ?1",
            [profile_id],
            |row| row.get(0),
        )
        .map_err(storage_error)?;
    if kind != "business" {
        return Err("Os módulos ERP estão disponíveis apenas no perfil Empresa.".into());
    }
    Ok(profile_id)
}

fn normalize_activity(activity: Option<&str>) -> Result<Option<String>, String> {
    match activity.map(str::trim) {
        None | Some("") => Ok(None),
        Some("commerce") => Ok(Some("commerce".into())),
        Some("industry") => Ok(Some("industry".into())),
        Some("services") => Ok(Some("services".into())),
        Some(_) => Err("Atividade MEI inválida. Use commerce, industry ou services.".into()),
    }
}

fn validate_month(month: &str) -> Result<(String, String), String> {
    let bytes = month.as_bytes();
    let ok = bytes.len() == 7
        && bytes[4] == b'-'
        && month[0..4].bytes().all(|b| b.is_ascii_digit())
        && month[5..7].bytes().all(|b| b.is_ascii_digit());
    if !ok {
        return Err("Mês inválido. Use o formato AAAA-MM.".into());
    }
    let year: i64 = month[0..4]
        .parse()
        .map_err(|_| "Ano inválido.".to_string())?;
    let month_number: i64 = month[5..7]
        .parse()
        .map_err(|_| "Mês inválido.".to_string())?;
    if !(1..=12).contains(&month_number) || !(1..=9999).contains(&year) {
        return Err("Mês inválido. Use o formato AAAA-MM.".into());
    }
    let (next_year, next_month) = if month_number == 12 {
        (year + 1, 1)
    } else {
        (year, month_number + 1)
    };
    Ok((
        format!("{month}-01"),
        format!("{next_year:04}-{next_month:02}-01"),
    ))
}

fn add_total(total: &mut i64, amount: i64) -> Result<(), String> {
    *total = total
        .checked_add(amount)
        .ok_or("Total do relatório excede o limite permitido.")?;
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyProfile {
    pub id: i64,
    pub name: String,
    pub document: Option<String>,
    pub legal_name: Option<String>,
    pub city: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompanyProfileInput {
    pub document: String,
    pub legal_name: String,
    pub city: String,
}

fn clean_optional(value: &str, max: usize, label: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max {
        return Err(format!("{label}: use até {max} caracteres."));
    }
    if value.chars().any(char::is_control) {
        return Err(format!("{label}: remova quebras de linha."));
    }
    Ok(Some(value.to_owned()))
}

fn read_company_profile(
    connection: &Connection,
    profile_id: i64,
) -> Result<CompanyProfile, String> {
    connection
        .query_row(
            "SELECT id, name, document, legal_name, city FROM profiles WHERE id = ?1",
            [profile_id],
            |row| {
                Ok(CompanyProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    document: row.get(2)?,
                    legal_name: row.get(3)?,
                    city: row.get(4)?,
                })
            },
        )
        .map_err(storage_error)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeiCategory {
    pub id: i64,
    pub name: String,
    pub activity: Option<String>,
}

fn mei_categories(connection: &Connection, profile_id: i64) -> Result<Vec<MeiCategory>, String> {
    let mut statement = connection
        .prepare("SELECT id, name, mei_activity FROM categories WHERE profile_id = ?1 AND type = 'income' ORDER BY name COLLATE NOCASE, id")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(MeiCategory {
                id: row.get(0)?,
                name: row.get(1)?,
                activity: row.get(2)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeiTransactionRow {
    pub transaction_id: i64,
    pub description: String,
    pub date: String,
    pub amount: i64,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub category_activity: Option<String>,
    pub activity_override: Option<String>,
    pub resolved_activity: String,
    pub activity_from_category: bool,
    pub doc_issued: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeiTotals {
    pub revenda_sem_doc: i64,
    pub revenda_com_doc: i64,
    pub industria_sem_doc: i64,
    pub industria_com_doc: i64,
    pub servicos_sem_doc: i64,
    pub servicos_com_doc: i64,
    pub total: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeiReportData {
    pub company: CompanyProfile,
    pub month: String,
    pub period_label: String,
    pub transactions: Vec<MeiTransactionRow>,
    pub totals: MeiTotals,
    pub unclassified_count: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeiTransactionInput {
    pub transaction_id: i64,
    pub activity: String,
    pub doc_issued: bool,
}

impl Database {
    pub fn company_profile(&self) -> Result<CompanyProfile, String> {
        let profile_id = ensure_business(self)?;
        read_company_profile(&self.connection, profile_id)
    }

    pub fn save_company_profile(
        &mut self,
        input: CompanyProfileInput,
    ) -> Result<CompanyProfile, String> {
        let profile_id = ensure_business(self)?;
        let document = clean_optional(&input.document, 40, "CNPJ/CPF")?;
        let legal_name = clean_optional(&input.legal_name, 120, "Empreendedor individual")?;
        let city = clean_optional(&input.city, 120, "Cidade/UF")?;
        self.connection
            .execute(
                "UPDATE profiles SET document=?1, legal_name=?2, city=?3, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?4",
                params![document, legal_name, city, profile_id],
            )
            .map_err(storage_error)?;
        read_company_profile(&self.connection, profile_id)
    }

    pub fn list_mei_categories(&self) -> Result<Vec<MeiCategory>, String> {
        let profile_id = ensure_business(self)?;
        mei_categories(&self.connection, profile_id)
    }

    pub fn set_mei_category_activity(
        &mut self,
        category_id: i64,
        activity: Option<String>,
    ) -> Result<Vec<MeiCategory>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(category_id)?;
        let activity = normalize_activity(activity.as_deref())?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "UPDATE categories SET mei_activity=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3 AND type='income'",
                params![activity, category_id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Categoria de receita não encontrada. Atualize a lista.".into());
        }
        let result = mei_categories(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn save_mei_transaction(
        &mut self,
        input: MeiTransactionInput,
    ) -> Result<MeiReportData, String> {
        let profile_id = ensure_business(self)?;
        validate_id(input.transaction_id)?;
        let activity = normalize_activity(Some(&input.activity))?
            .ok_or("Informe a atividade MEI da receita.")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let date: String = tx
            .query_row(
                "SELECT date FROM transactions WHERE id=?1 AND profile_id=?2 AND type='income'",
                params![input.transaction_id, profile_id],
                |row| row.get(0),
            )
            .map_err(|_| "Receita não encontrada. Atualize a lista.".to_string())?;
        tx.execute(
            "INSERT INTO transaction_mei(transaction_id, profile_id, activity, doc_issued) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(transaction_id) DO UPDATE SET activity=excluded.activity, doc_issued=excluded.doc_issued, profile_id=excluded.profile_id, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            params![input.transaction_id, profile_id, activity, if input.doc_issued { 1 } else { 0 }],
        )
        .map_err(storage_error)?;
        tx.commit().map_err(storage_error)?;
        self.mei_report(date[0..7].to_string())
    }

    pub fn mei_report(&self, month: String) -> Result<MeiReportData, String> {
        let profile_id = ensure_business(self)?;
        let (start, end) = validate_month(&month)?;
        let company = read_company_profile(&self.connection, profile_id)?;
        let mut statement = self
            .connection
            .prepare(
                "SELECT t.id, t.description, t.date, t.amount, t.category_id, c.name, c.mei_activity, tm.activity, COALESCE(tm.doc_issued, 0)
                 FROM transactions t
                 LEFT JOIN categories c ON c.id = t.category_id
                 LEFT JOIN transaction_mei tm ON tm.transaction_id = t.id
                 WHERE t.profile_id = ?1 AND t.type = 'income' AND t.status = 'posted'
                   AND t.date >= ?2 AND t.date < ?3
                 ORDER BY t.date, t.id",
            )
            .map_err(storage_error)?;
        let mapped = statement
            .query_map(params![profile_id, start, end], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, i64>(8)?,
                ))
            })
            .map_err(storage_error)?;
        let mut transactions = Vec::new();
        let mut totals = MeiTotals::default();
        let mut unclassified_count = 0;
        for row in mapped {
            let (
                transaction_id,
                description,
                date,
                amount,
                category_id,
                category_name,
                category_activity,
                activity_override,
                doc_issued,
            ) = row.map_err(storage_error)?;
            let resolved_activity = activity_override
                .clone()
                .or_else(|| category_activity.clone())
                .unwrap_or_else(|| "services".to_string());
            let activity_from_category = activity_override.is_none() && category_activity.is_some();
            if activity_override.is_none() && category_activity.is_none() {
                unclassified_count += 1;
            }
            let doc_issued = doc_issued != 0;
            match (resolved_activity.as_str(), doc_issued) {
                ("commerce", false) => add_total(&mut totals.revenda_sem_doc, amount)?,
                ("commerce", true) => add_total(&mut totals.revenda_com_doc, amount)?,
                ("industry", false) => add_total(&mut totals.industria_sem_doc, amount)?,
                ("industry", true) => add_total(&mut totals.industria_com_doc, amount)?,
                (_, false) => add_total(&mut totals.servicos_sem_doc, amount)?,
                (_, true) => add_total(&mut totals.servicos_com_doc, amount)?,
            }
            transactions.push(MeiTransactionRow {
                transaction_id,
                description,
                date,
                amount,
                category_id,
                category_name,
                category_activity,
                activity_override,
                resolved_activity,
                activity_from_category,
                doc_issued,
            });
        }
        let mut total = 0;
        for value in [
            totals.revenda_sem_doc,
            totals.revenda_com_doc,
            totals.industria_sem_doc,
            totals.industria_com_doc,
            totals.servicos_sem_doc,
            totals.servicos_com_doc,
        ] {
            add_total(&mut total, value)?;
        }
        totals.total = total;
        let period_label = format!("{}/{}", &month[5..7], &month[0..4]);
        Ok(MeiReportData {
            company,
            month,
            period_label,
            transactions,
            totals,
            unclassified_count,
        })
    }
}
