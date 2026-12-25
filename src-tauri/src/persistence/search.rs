use super::Database;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

pub fn normalize(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            '\u{0300}'..='\u{036f}' => None,
            c if matches!(
                c,
                '\u{00e1}' | '\u{00e0}' | '\u{00e2}' | '\u{00e3}' | '\u{00e4}'
            ) =>
            {
                Some('a')
            }
            c if matches!(c, '\u{00e9}' | '\u{00e8}' | '\u{00ea}' | '\u{00eb}') => Some('e'),
            c if matches!(c, '\u{00ed}' | '\u{00ec}' | '\u{00ee}' | '\u{00ef}') => Some('i'),
            c if matches!(
                c,
                '\u{00f3}' | '\u{00f2}' | '\u{00f4}' | '\u{00f5}' | '\u{00f6}'
            ) =>
            {
                Some('o')
            }
            c if matches!(c, '\u{00fa}' | '\u{00f9}' | '\u{00fb}' | '\u{00fc}') => Some('u'),
            '\u{00e7}' => Some('c'),
            '\u{00f1}' => Some('n'),
            _ => Some(c),
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRecord {
    pub kind: String,
    pub id: i64,
    pub title: String,
    pub context: String,
    pub date: Option<String>,
    pub amount: Option<String>,
    pub state: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub items: Vec<SearchRecord>,
    pub page: i64,
    pub has_more: bool,
}

fn records_sql(profile_param: &str) -> String {
    format!("
SELECT 'transaction' kind,t.id,t.description title,
 a.name || COALESCE(' ? ' || d.name,'') || COALESCE(' ? ' || c.name,'') || COALESCE(' ? ' || m.name,'') || COALESCE(' ? ' || t.notes,'') context,
 t.date,CAST(t.amount AS TEXT) amount,t.status state
FROM transactions t JOIN accounts a ON a.id=t.account_id LEFT JOIN accounts d ON d.id=t.destination_account_id LEFT JOIN categories c ON c.id=t.category_id LEFT JOIN financial_metadata m ON m.id=t.merchant_id
WHERE t.profile_id={profile_param}
UNION ALL SELECT 'account',id,name,type,NULL,NULL,CASE active WHEN 1 THEN 'active' ELSE 'archived' END FROM accounts WHERE profile_id={profile_param}
UNION ALL SELECT 'category',c.id,c.name,c.type || COALESCE(' ? ' || p.name,''),NULL,NULL,CASE c.active WHEN 1 THEN 'active' ELSE 'archived' END FROM categories c LEFT JOIN categories p ON p.id=c.parent_id WHERE c.profile_id={profile_param}
UNION ALL SELECT 'card',id,name,institution || COALESCE(' ? ' || last_four,''),NULL,NULL,CASE active WHEN 1 THEN 'active' ELSE 'archived' END FROM credit_cards WHERE profile_id={profile_param}
UNION ALL SELECT 'merchant',id,name,'Estabelecimento',NULL,NULL,CASE active WHEN 1 THEN 'active' ELSE 'archived' END FROM financial_metadata WHERE kind='merchant' AND profile_id={profile_param}")
}
fn record(r: &rusqlite::Row<'_>) -> rusqlite::Result<SearchRecord> {
    Ok(SearchRecord {
        kind: r.get(0)?,
        id: r.get(1)?,
        title: r.get(2)?,
        context: r.get(3)?,
        date: r.get(4)?,
        amount: r.get(5)?,
        state: r.get(6)?,
    })
}
impl Database {
    pub fn search(&self, query: &str, page: i64) -> Result<SearchPage, String> {
        let query = normalize(query.trim());
        if query.chars().count() > 120
            || query.chars().any(char::is_control)
            || !(0..=1000000).contains(&page)
        {
            return Err("Busca inv?lida: at? 120 caracteres e p?gina v?lida.".into());
        }
        if query.chars().count() < 3 {
            return Ok(SearchPage {
                items: vec![],
                page: 0,
                has_more: false,
            });
        }
        let profile_id = self.active_profile_id()?;
        let indexed = format!("\"{}\"", query.replace('"', "\"\""));
        let records = format!("
SELECT 'transaction' kind,t.id,t.description title,
 a.name || COALESCE(' ? ' || d.name,'') || COALESCE(' ? ' || c.name,'') || COALESCE(' ? ' || m.name,'') || COALESCE(' ? ' || t.notes,'') context,
 t.date,CAST(t.amount AS TEXT) amount,t.status state
FROM transactions t JOIN accounts a ON a.id=t.account_id LEFT JOIN accounts d ON d.id=t.destination_account_id LEFT JOIN categories c ON c.id=t.category_id LEFT JOIN financial_metadata m ON m.id=t.merchant_id
WHERE t.profile_id=?4 AND t.id IN (
    SELECT rowid AS id FROM transaction_search WHERE transaction_search MATCH ?3
    UNION SELECT id FROM transactions WHERE profile_id=?4 AND account_id IN (SELECT id FROM accounts WHERE profile_id=?4 AND instr(dv_search(name),?1)>0)
    UNION SELECT id FROM transactions WHERE profile_id=?4 AND destination_account_id IN (SELECT id FROM accounts WHERE profile_id=?4 AND instr(dv_search(name),?1)>0)
    UNION SELECT id FROM transactions WHERE profile_id=?4 AND category_id IN (SELECT id FROM categories WHERE profile_id=?4 AND instr(dv_search(name),?1)>0)
    UNION SELECT id FROM transactions WHERE profile_id=?4 AND merchant_id IN (SELECT id FROM financial_metadata WHERE kind='merchant' AND profile_id=?4 AND instr(dv_search(name),?1)>0)
    ORDER BY id DESC LIMIT ?5
)
UNION ALL SELECT 'account',id,name,type,NULL,NULL,CASE active WHEN 1 THEN 'active' ELSE 'archived' END FROM accounts WHERE profile_id=?4 AND instr(dv_search(name),?1)>0
UNION ALL SELECT 'category',c.id,c.name,c.type || COALESCE(' ? ' || p.name,''),NULL,NULL,CASE c.active WHEN 1 THEN 'active' ELSE 'archived' END FROM categories c LEFT JOIN categories p ON p.id=c.parent_id WHERE c.profile_id=?4 AND (instr(dv_search(c.name),?1)>0 OR instr(dv_search(COALESCE(p.name,'')),?1)>0)
UNION ALL SELECT 'card',id,name,institution || COALESCE(' ? ' || last_four,''),NULL,NULL,CASE active WHEN 1 THEN 'active' ELSE 'archived' END FROM credit_cards WHERE profile_id=?4 AND instr(dv_search(name || ' ' || COALESCE(institution,'') || ' ' || COALESCE(last_four,'')),?1)>0
UNION ALL SELECT 'merchant',id,name,'Estabelecimento',NULL,NULL,CASE active WHEN 1 THEN 'active' ELSE 'archived' END FROM financial_metadata WHERE kind='merchant' AND profile_id=?4 AND instr(dv_search(name),?1)>0");
        let sql = format!("SELECT * FROM ({records}) ORDER BY kind,id DESC LIMIT 21 OFFSET ?2");
        let mut statement = self.connection.prepare(&sql).map_err(|e| e.to_string())?;
        let mut items = statement
            .query_map(
                params![query, page * 20, indexed, profile_id, page * 20 + 21],
                record,
            )
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let has_more = items.len() > 20;
        items.truncate(20);
        Ok(SearchPage {
            items,
            page,
            has_more,
        })
    }

    pub fn search_record(&self, kind: &str, id: i64) -> Result<SearchRecord, String> {
        crate::domain::validate_id(id)?;
        let profile_id = self.active_profile_id()?;
        let records = records_sql("?3");
        self.connection
            .query_row(
                &format!("SELECT * FROM ({records}) WHERE kind=?1 AND id=?2"),
                params![kind, id, profile_id],
                record,
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or("Registro n?o encontrado. Ele pode ter sido exclu?do.".into())
    }
}
