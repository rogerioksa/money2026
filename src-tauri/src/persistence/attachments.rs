use super::Database;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};
pub const MAX_FILE: usize = 10 * 1024 * 1024;
#[cfg(test)]
mod tests;
const MAX_TOTAL: i64 = 64 * 1024 * 1024;
#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attachment {
    pub id: i64,
    pub transaction_id: Option<i64>,
    pub purchase_id: Option<i64>,
    pub document_type: String,
    pub original_name: String,
    pub internal_name: String,
    pub mime: String,
    pub size: i64,
    pub sha256: String,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentData {
    pub attachment: Attachment,
    pub bytes: Vec<u8>,
}
pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn target(kind: &str, id: i64) -> Result<(Option<i64>, Option<i64>), String> {
    crate::domain::validate_id(id)?;
    match kind {
        "transaction" => Ok((Some(id), None)),
        "purchase" => Ok((None, Some(id))),
        _ => Err("Vínculo de anexo inválido.".into()),
    }
}
fn validate_owner(
    c: &Connection,
    profile_id: i64,
    transaction: Option<i64>,
    purchase: Option<i64>,
) -> Result<(), String> {
    if let Some(id) = transaction {
        let exists: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM transactions WHERE id=?1 AND profile_id=?2)",
                params![id, profile_id],
                |r| r.get(0),
            )
            .map_err(error)?;
        if !exists {
            return Err("Vínculo de anexo inválido.".into());
        }
    }
    if let Some(id) = purchase {
        let exists: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM card_purchases WHERE id=?1 AND profile_id=?2)",
                params![id, profile_id],
                |r| r.get(0),
            )
            .map_err(error)?;
        if !exists {
            return Err("Vínculo de anexo inválido.".into());
        }
    }
    Ok(())
}
fn file_type(name: &str, bytes: &[u8]) -> Result<(&'static str, &'static str), String> {
    if bytes.is_empty() || bytes.len() > MAX_FILE {
        return Err("Anexo deve ter entre 1 byte e 10 MiB.".into());
    }
    super::planning::name_valid(name, 180)?;
    if name.contains(['/', '\\', ':']) || name == "." || name == ".." || name.ends_with(['.', ' '])
    {
        return Err("Nome de arquivo inválido.".into());
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "png" if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 33 => {
            Ok(("image/png", "png"))
        }
        "jpg" | "jpeg" if bytes.starts_with(&[255, 216, 255]) && bytes.ends_with(&[255, 217]) => {
            Ok(("image/jpeg", "jpg"))
        }
        "webp" if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => {
            Ok(("image/webp", "webp"))
        }
        "pdf"
            if bytes.starts_with(b"%PDF-")
                && bytes.windows(5).rev().take(1024).any(|w| w == b"%%EOF") =>
        {
            Ok(("application/pdf", "pdf"))
        }
        _ => Err("Tipo/conteúdo não permitido. Use PNG, JPEG, WebP ou PDF válidos.".into()),
    }
}
const COLUMNS:&str="id,transaction_id,purchase_id,document_type,original_name,internal_name,mime,size,sha256,created_at,updated_at";
fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: r.get(0)?,
        transaction_id: r.get(1)?,
        purchase_id: r.get(2)?,
        document_type: r.get(3)?,
        original_name: r.get(4)?,
        internal_name: r.get(5)?,
        mime: r.get(6)?,
        size: r.get(7)?,
        sha256: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
    })
}
// manifest e validate inspecionam o arquivo inteiro (todos os perfis) para backup.
pub(super) fn manifest(c: &Connection) -> Result<Vec<Attachment>, String> {
    let count: i64 = c
        .query_row("SELECT count(*) FROM attachments", [], |r| r.get(0))
        .map_err(error)?;
    if count > 1000 {
        return Err("Quantidade de anexos excede 1000.".into());
    }
    let mut q = c
        .prepare(&format!("SELECT {COLUMNS} FROM attachments ORDER BY id"))
        .map_err(error)?;
    let rows = q
        .query_map([], read)
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    Ok(rows)
}
pub(super) fn validate(c: &Connection) -> Result<(), String> {
    let mut total = 0;
    let entries = manifest(c)?;
    if entries.len() > 1000 {
        return Err("Quantidade de anexos excede 1000.".into());
    }
    for a in entries {
        crate::domain::validate_id(a.id)?;
        let bytes: Vec<u8> = c
            .query_row("SELECT content FROM attachments WHERE id=?1", [a.id], |r| {
                r.get(0)
            })
            .map_err(error)?;
        let (mime, ext) = file_type(&a.original_name, &bytes)?;
        if a.mime != mime
            || a.sha256 != hash(&bytes)
            || a.internal_name != format!("{}-{}.{}", a.id, a.sha256, ext)
            || a.size != bytes.len() as i64
        {
            return Err("Conteúdo ou metadados de anexo inconsistentes.".into());
        }
        total += a.size;
        if total > MAX_TOTAL {
            return Err("Anexos excedem 64 MiB nesta versão.".into());
        }
    }
    Ok(())
}
impl Database {
    pub fn attachments(&self, kind: &str, id: i64, page: i64) -> Result<Vec<Attachment>, String> {
        let (tx, purchase) = target(kind, id)?;
        if !(0..=20).contains(&page) {
            return Err("Página inválida.".into());
        }
        let profile_id = self.active_profile_id()?;
        validate_owner(&self.connection, profile_id, tx, purchase)?;
        let mut q=self.connection.prepare(&format!("SELECT {COLUMNS} FROM attachments WHERE profile_id=?1 AND transaction_id IS ?2 AND purchase_id IS ?3 ORDER BY id LIMIT 50 OFFSET ?4")).map_err(error)?;
        let rows = q
            .query_map(params![profile_id, tx, purchase, page * 50], read)
            .map_err(error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(error)?;
        Ok(rows)
    }
    pub fn add_attachment(
        &mut self,
        kind: &str,
        id: i64,
        document_type: &str,
        path: &Path,
    ) -> Result<i64, String> {
        let metadata = std::fs::symlink_metadata(path).map_err(error)?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() > MAX_FILE as u64
        {
            return Err(
                "Selecione um arquivo regular de até 10 MiB; links não são aceitos.".into(),
            );
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Nome inválido.")?;
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(error)?
            .take(MAX_FILE as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(error)?;
        self.store_attachment(kind, id, document_type, name, &bytes)
    }
    fn store_attachment(
        &mut self,
        kind: &str,
        id: i64,
        document_type: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<i64, String> {
        let (movement, purchase) = target(kind, id)?;
        let (mime, ext) = file_type(name, bytes)?;
        if !["proof", "receipt", "invoice", "other"].contains(&document_type) {
            return Err("Tipo de documento inválido.".into());
        }
        let profile_id = self.active_profile_id()?;
        validate_owner(&self.connection, profile_id, movement, purchase)?;
        let digest = hash(bytes);
        let tx = self.connection.transaction().map_err(error)?;
        let duplicate:Option<i64>=tx.query_row("SELECT id FROM attachments WHERE profile_id=?1 AND transaction_id IS ?2 AND purchase_id IS ?3 AND sha256=?4",params![profile_id,movement,purchase,digest],|r|r.get(0)).optional().map_err(error)?;
        if let Some(existing) = duplicate {
            return Ok(existing);
        }
        let (count, total): (i64, i64) = tx
            .query_row(
                "SELECT count(*),COALESCE(sum(size),0) FROM attachments WHERE profile_id=?1",
                [profile_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(error)?;
        if count >= 1000 || total + bytes.len() as i64 > MAX_TOTAL {
            return Err("Limite de armazenamento: 1000 anexos ou 64 MiB.".into());
        }
        // O identificador e internal_name são únicos no arquivo inteiro, não por perfil.
        let next: i64 = tx
            .query_row("SELECT COALESCE(max(id),0)+1 FROM attachments", [], |r| {
                r.get(0)
            })
            .map_err(error)?;
        crate::domain::validate_id(next)?;
        tx.execute("INSERT INTO attachments(id,transaction_id,purchase_id,document_type,original_name,internal_name,mime,size,sha256,content,profile_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",params![next,movement,purchase,document_type,name,format!("{next}-{digest}.{ext}"),mime,bytes.len() as i64,digest,bytes,profile_id]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(next)
    }
    pub fn attachment_data(&self, id: i64) -> Result<AttachmentData, String> {
        crate::domain::validate_id(id)?;
        let profile_id = self.active_profile_id()?;
        let a = self
            .connection
            .query_row(
                &format!("SELECT {COLUMNS} FROM attachments WHERE id=?1 AND profile_id=?2"),
                params![id, profile_id],
                read,
            )
            .map_err(error)?;
        let bytes: Vec<u8> = self
            .connection
            .query_row(
                "SELECT content FROM attachments WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
                |r| r.get(0),
            )
            .map_err(error)?;
        let (mime, ext) = file_type(&a.original_name, &bytes)?;
        if hash(&bytes) != a.sha256
            || mime != a.mime
            || a.internal_name != format!("{}-{}.{}", a.id, a.sha256, ext)
        {
            return Err("Anexo falhou na verificação de integridade.".into());
        }
        Ok(AttachmentData {
            attachment: a,
            bytes,
        })
    }
    pub fn remove_attachment(&mut self, id: i64) -> Result<(), String> {
        crate::domain::validate_id(id)?;
        let profile_id = self.active_profile_id()?;
        if self
            .connection
            .execute(
                "DELETE FROM attachments WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
            )
            .map_err(error)?
            != 1
        {
            return Err("Anexo não encontrado.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod profile_scope_tests {
    use super::*;
    use crate::domain::AccountInput;
    use crate::persistence::auth::ProfileInput;
    use crate::persistence::transactions::Movement;

    fn png() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.resize(40, 0);
        bytes
    }

    fn transaction(db: &mut Database, name: &str) -> i64 {
        db.save_account(AccountInput {
            id: None,
            name: name.into(),
            kind: "checking".into(),
            initial_balance: 1_000,
        })
        .unwrap();
        let account = db.list_accounts().unwrap()[0].id;
        db.save_transaction(Movement {
            id: None,
            description: format!("Compra {name}"),
            amount: 100,
            kind: "expense".into(),
            date: "2026-10-01".into(),
            account_id: account,
            destination_account_id: None,
            destination_invoice_id: None,
            category_id: None,
            status: "posted".into(),
            notes: None,
            details: None,
        })
        .unwrap();
        db.list_transactions().unwrap()[0].id.unwrap()
    }

    #[test]
    fn attachments_are_isolated_between_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(&dir.path().join("db.sqlite")).unwrap();
        let personal = db.list_profiles().unwrap()[0].id;
        let personal_tx = transaction(&mut db, "Pessoal");
        let bytes = png();
        let personal_attachment = db
            .store_attachment("transaction", personal_tx, "receipt", "nota.png", &bytes)
            .unwrap();

        let business = db
            .create_profile(ProfileInput {
                name: "Empresa".into(),
                kind: "business".into(),
            })
            .unwrap();
        db.set_active_profile(business.id).unwrap();
        assert!(db.attachments("transaction", personal_tx, 0).is_err());
        assert!(db
            .store_attachment("transaction", personal_tx, "receipt", "nota.png", &bytes)
            .is_err());
        assert!(db.attachment_data(personal_attachment).is_err());
        assert!(db.remove_attachment(personal_attachment).is_err());

        let business_tx = transaction(&mut db, "Empresa");
        let business_attachment = db
            .store_attachment("transaction", business_tx, "receipt", "nota.png", &bytes)
            .unwrap();
        assert_ne!(business_attachment, personal_attachment);
        assert_eq!(
            db.attachments("transaction", business_tx, 0).unwrap().len(),
            1
        );
        assert_eq!(
            db.attachment_data(business_attachment).unwrap().bytes,
            bytes
        );
        // O manifesto de backup continua cobrindo todos os perfis do arquivo.
        assert_eq!(manifest(&db.connection).unwrap().len(), 2);

        db.set_active_profile(personal).unwrap();
        assert_eq!(
            db.attachments("transaction", personal_tx, 0).unwrap()[0].id,
            personal_attachment
        );
        assert!(db.attachment_data(business_attachment).is_err());
        assert!(db.remove_attachment(business_attachment).is_err());
    }
}
