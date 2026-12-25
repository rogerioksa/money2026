use super::Database;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const PBKDF2_ITERATIONS: i64 = 120_000;
const HASH_LEN: usize = 32;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    pub has_password: bool,
    pub authenticated: bool,
    pub active_profile_id: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileInput {
    pub name: String,
    pub kind: String,
}

fn storage_error(error: rusqlite::Error) -> String {
    format!("Não foi possível acessar o banco local: {error}")
}

fn normalize_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err("Informe um nome de perfil com 1 a 120 caracteres.".into());
    }
    Ok(name.to_string())
}

fn normalize_kind(kind: &str) -> Result<String, String> {
    match kind.trim() {
        "personal" => Ok("personal".into()),
        "business" => Ok("business".into()),
        _ => Err("Tipo de perfil inválido. Use personal ou business.".into()),
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k = [0u8; BLOCK];
    if key.len() > BLOCK {
        let digest = Sha256::digest(key);
        k[..digest.len()].copy_from_slice(&digest);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner);
    let out = outer.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], iterations: u32, out_len: usize) -> Vec<u8> {
    let mut dk = Vec::with_capacity(out_len);
    let mut block_index: u32 = 1;
    while dk.len() < out_len {
        let mut u = {
            let mut data = salt.to_vec();
            data.extend_from_slice(&block_index.to_be_bytes());
            hmac_sha256(password, &data)
        };
        let mut t = u;
        for _ in 1..iterations {
            u = hmac_sha256(password, &u);
            for (ti, ui) in t.iter_mut().zip(u.iter()) {
                *ti ^= *ui;
            }
        }
        dk.extend_from_slice(&t);
        block_index += 1;
    }
    dk.truncate(out_len);
    dk
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("Hash inválido.".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "Hash inválido.".to_string()))
        .collect()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn hash_password(connection: &Connection, password: &str) -> Result<(String, String, i64), String> {
    if password.trim().len() < 4 {
        return Err("A senha deve ter pelo menos 4 caracteres.".into());
    }
    let salt: String = connection
        .query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))
        .map_err(storage_error)?;
    let salt_bytes = hex_decode(&salt)?;
    let hash = pbkdf2_sha256(
        password.as_bytes(),
        &salt_bytes,
        PBKDF2_ITERATIONS as u32,
        HASH_LEN,
    );
    Ok((hex_encode(&hash), salt, PBKDF2_ITERATIONS))
}

fn verify_password(connection: &Connection, password: &str) -> Result<bool, String> {
    let row: Option<(String, String, i64)> = connection
        .query_row(
            "SELECT password_hash, salt, iterations FROM auth_credentials WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage_error)?;
    let Some((expected_hash, salt, iterations)) = row else {
        return Ok(false);
    };
    let salt_bytes = hex_decode(&salt)?;
    let iterations_u32 = u32::try_from(iterations)
        .map_err(|_| "Configuração de senha inválida.".to_string())?;
    let actual = pbkdf2_sha256(password.as_bytes(), &salt_bytes, iterations_u32, HASH_LEN);
    let expected = hex_decode(&expected_hash)?;
    Ok(constant_time_eq(&actual, &expected))
}

fn has_password(connection: &Connection) -> Result<bool, String> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM auth_credentials WHERE id = 1)",
            [],
            |row| row.get(0),
        )
        .map_err(storage_error)
}

pub(crate) fn active_profile_id(connection: &Connection) -> Result<Option<i64>, String> {
    connection
        .query_row(
            "SELECT id FROM profiles WHERE active = 1 ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)
}

fn profiles(connection: &Connection) -> Result<Vec<Profile>, String> {
    let mut stmt = connection
        .prepare(
            "SELECT id, name, kind, active, created_at, updated_at
             FROM profiles ORDER BY active DESC, name COLLATE NOCASE, id",
        )
        .map_err(storage_error)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Profile {
                id: row.get(0)?,
                name: row.get(1)?,
                kind: row.get(2)?,
                active: row.get::<_, i64>(3)? == 1,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })
        .map_err(storage_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(storage_error)?;
    Ok(rows)
}

impl Database {
    pub fn has_password(&self) -> Result<bool, String> {
        has_password(&self.connection)
    }

    pub fn auth_status(&self, authenticated: bool) -> Result<AuthStatus, String> {
        let has_password = has_password(&self.connection)?;
        let active_profile_id = active_profile_id(&self.connection)?;
        Ok(AuthStatus {
            has_password,
            authenticated: has_password && authenticated,
            active_profile_id,
        })
    }

    pub fn auth_setup(&mut self, password: String) -> Result<AuthStatus, String> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        if has_password(&tx)? {
            return Err("A senha já foi configurada. Use o login.".into());
        }
        let (hash, salt, iterations) = hash_password(&tx, &password)?;
        tx.execute(
            "INSERT INTO auth_credentials (id, password_hash, salt, iterations) VALUES (1, ?1, ?2, ?3)",
            params![hash, salt, iterations],
        )
        .map_err(storage_error)?;
        tx.commit().map_err(storage_error)?;
        self.auth_status(true)
    }

    pub fn auth_login(&self, password: String) -> Result<AuthStatus, String> {
        if !has_password(&self.connection)? {
            return Err("Nenhuma senha configurada. Crie uma senha primeiro.".into());
        }
        if !verify_password(&self.connection, &password)? {
            return Err("Senha incorreta.".into());
        }
        self.auth_status(true)
    }

    pub fn auth_logout(&self) -> Result<AuthStatus, String> {
        self.auth_status(false)
    }

    pub fn auth_change_password(
        &mut self,
        current: String,
        next: String,
    ) -> Result<AuthStatus, String> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        if !has_password(&tx)? {
            return Err("Nenhuma senha configurada.".into());
        }
        if !verify_password(&tx, &current)? {
            return Err("Senha atual incorreta.".into());
        }
        let (hash, salt, iterations) = hash_password(&tx, &next)?;
        tx.execute(
            "UPDATE auth_credentials SET password_hash=?1, salt=?2, iterations=?3, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1",
            params![hash, salt, iterations],
        )
        .map_err(storage_error)?;
        tx.commit().map_err(storage_error)?;
        self.auth_status(true)
    }

    pub fn list_profiles(&self) -> Result<Vec<Profile>, String> {
        profiles(&self.connection)
    }

    pub fn create_profile(&mut self, input: ProfileInput) -> Result<Profile, String> {
        let name = normalize_name(&input.name)?;
        let kind = normalize_kind(&input.kind)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM profiles WHERE lower(name)=lower(?1))",
                params![name],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        if exists {
            return Err("Já existe um perfil com esse nome.".into());
        }
        tx.execute(
            "INSERT INTO profiles (name, kind, active) VALUES (?1, ?2, 0)",
            params![name, kind],
        )
        .map_err(storage_error)?;
        let id = tx.last_insert_rowid();
        let profile = tx
            .query_row(
                "SELECT id, name, kind, active, created_at, updated_at FROM profiles WHERE id=?1",
                params![id],
                |row| {
                    Ok(Profile {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        active: row.get::<_, i64>(3)? == 1,
                        created_at: row.get(4)?,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .map_err(storage_error)?;
        tx.commit().map_err(storage_error)?;
        Ok(profile)
    }

    pub fn update_profile(&mut self, id: i64, input: ProfileInput) -> Result<Profile, String> {
        crate::domain::validate_id(id)?;
        let name = normalize_name(&input.name)?;
        let kind = normalize_kind(&input.kind)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM profiles WHERE id=?1)",
                params![id],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        if !exists {
            return Err("Perfil não encontrado. Atualize a lista.".into());
        }
        let dup: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM profiles WHERE lower(name)=lower(?1) AND id!=?2)",
                params![name, id],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        if dup {
            return Err("Já existe um perfil com esse nome.".into());
        }
        tx.execute(
            "UPDATE profiles SET name=?1, kind=?2, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?3",
            params![name, kind, id],
        )
        .map_err(storage_error)?;
        let profile = tx
            .query_row(
                "SELECT id, name, kind, active, created_at, updated_at FROM profiles WHERE id=?1",
                params![id],
                |row| {
                    Ok(Profile {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        active: row.get::<_, i64>(3)? == 1,
                        created_at: row.get(4)?,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .map_err(storage_error)?;
        tx.commit().map_err(storage_error)?;
        Ok(profile)
    }

    pub fn set_active_profile(&mut self, id: i64) -> Result<Profile, String> {
        crate::domain::validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM profiles WHERE id=?1)",
                params![id],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        if !exists {
            return Err("Perfil não encontrado. Atualize a lista.".into());
        }
        tx.execute("UPDATE profiles SET active=0, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE active=1 AND id!=?1", params![id])
            .map_err(storage_error)?;
        tx.execute("UPDATE profiles SET active=1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?1", params![id])
            .map_err(storage_error)?;
        tx.execute(
            "UPDATE app_settings SET active_profile_id=?1 WHERE id=1",
            params![id],
        )
        .map_err(storage_error)?;
        let profile = tx
            .query_row(
                "SELECT id, name, kind, active, created_at, updated_at FROM profiles WHERE id=?1",
                params![id],
                |row| {
                    Ok(Profile {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        active: row.get::<_, i64>(3)? == 1,
                        created_at: row.get(4)?,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .map_err(storage_error)?;
        tx.commit().map_err(storage_error)?;
        Ok(profile)
    }
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod auth_tests;
