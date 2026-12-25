use super::Database;
use crate::domain::{normalized_name, validate_id, MAX_CENTS};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};

fn storage_error(error: rusqlite::Error) -> String {
    format!("Não foi possível acessar o banco local: {error}")
}

pub(super) fn ensure_business(db: &Database) -> Result<i64, String> {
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

fn optional_field(
    value: Option<String>,
    max: usize,
    label: &str,
) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(value) => {
            let value = value.trim().to_string();
            if value.is_empty() {
                return Ok(None);
            }
            if value.chars().count() > max {
                return Err(format!("{label}: use até {max} caracteres."));
            }
            if value.chars().any(char::is_control) {
                return Err(format!("{label}: remova quebras de linha."));
            }
            Ok(Some(value))
        }
    }
}

fn required_text(value: &str, max: usize, label: &str) -> Result<String, String> {
    let value = normalized_name(value)?;
    if value.chars().count() > max {
        return Err(format!("{label}: use até {max} caracteres."));
    }
    Ok(value)
}

fn validate_money(value: i64, label: &str) -> Result<(), String> {
    if !(0..=MAX_CENTS).contains(&value) {
        return Err(format!("{label}: valor inválido."));
    }
    Ok(())
}

pub(super) fn normalize_access_key(value: Option<&str>) -> Result<Option<String>, String> {
    let Some(value) = value else { return Ok(None) };
    let key: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    if key.is_empty() {
        return Ok(None);
    }
    if key.chars().count() != 44 || !key.chars().all(|c| c.is_ascii_digit()) {
        return Err("Chave de acesso: informe os 44 dígitos da NF-e.".into());
    }
    Ok(Some(key))
}

fn validate_date(value: &str, label: &str) -> Result<String, String> {
    let value = value.trim();
    let bytes = value.as_bytes();
    let ok = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && value[0..4].bytes().all(|b| b.is_ascii_digit())
        && value[5..7].bytes().all(|b| b.is_ascii_digit())
        && value[8..10].bytes().all(|b| b.is_ascii_digit());
    if !ok {
        return Err(format!("{label}: data inválida. Use o formato AAAA-MM-DD."));
    }
    Ok(value.to_owned())
}

fn optional_date(value: Option<String>, label: &str) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) => validate_date(&value, label).map(Some),
    }
}

fn normalize_partner_kind(kind: &str) -> Result<String, String> {
    match kind.trim() {
        "" => Ok("customer".into()),
        "customer" => Ok("customer".into()),
        "supplier" => Ok("supplier".into()),
        "both" => Ok("both".into()),
        _ => Err("Tipo de cliente/fornecedor inválido. Use customer, supplier ou both.".into()),
    }
}

fn normalize_status(status: &str, allowed: &[&str], label: &str) -> Result<String, String> {
    let status = status.trim();
    if allowed.contains(&status) {
        return Ok(status.to_owned());
    }
    Err(format!(
        "Status inválido para {label}. Use: {}.",
        allowed.join(", ")
    ))
}

fn validate_quantity(quantity: i64, label: &str) -> Result<(), String> {
    if !(1..=1_000_000).contains(&quantity) {
        return Err(format!(
            "{label}: informe uma quantidade entre 1 e 1.000.000."
        ));
    }
    Ok(())
}

pub(super) const STOCK_QUANTITY_SCALE: i64 = 10_000;
const MAX_STOCK_QUANTITY: i64 = 1_000_000_000 * STOCK_QUANTITY_SCALE;

pub(super) fn format_stock_quantity(quantity: i64) -> String {
    let whole = quantity / STOCK_QUANTITY_SCALE;
    let fraction = quantity % STOCK_QUANTITY_SCALE;
    if fraction == 0 {
        return whole.to_string();
    }
    format!("{whole}.{fraction:04}")
        .trim_end_matches('0')
        .to_string()
}

pub(super) fn parse_stock_quantity(raw: &str) -> Result<i64, String> {
    let raw = raw.trim();
    let raw = raw.strip_prefix('+').unwrap_or(raw);
    if raw.is_empty() || (raw.contains(',') && raw.contains('.')) {
        return Err("Quantidade inválida. Use até quatro casas decimais.".into());
    }
    let normalized = raw.replace(',', ".");
    let mut parts = normalized.split('.');
    let whole = parts.next().unwrap_or("");
    let fraction = parts.next().unwrap_or("");
    if parts.next().is_some()
        || (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 4
    {
        return Err("Quantidade inválida. Use até quatro casas decimais.".into());
    }
    let whole = if whole.is_empty() {
        0
    } else {
        whole
            .parse::<i64>()
            .map_err(|_| "Quantidade inválida.".to_string())?
    };
    let fraction = if fraction.is_empty() {
        0
    } else {
        fraction
            .parse::<i64>()
            .map_err(|_| "Quantidade inválida.".to_string())?
            * 10i64.pow((4 - fraction.len()) as u32)
    };
    let quantity = whole
        .checked_mul(STOCK_QUANTITY_SCALE)
        .and_then(|value| value.checked_add(fraction))
        .filter(|value| *value <= MAX_STOCK_QUANTITY)
        .ok_or("Quantidade excede o limite permitido.")?;
    Ok(quantity)
}

fn compute_total(quantity: i64, unit_price: i64) -> Result<i64, String> {
    let total = quantity
        .checked_mul(unit_price)
        .filter(|t| *t <= MAX_CENTS)
        .ok_or("O total do lançamento excede o valor máximo permitido.")?;
    Ok(total)
}

// ---------------------------------------------------------------------------
// Clientes e Fornecedores
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpPartner {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub document: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErpPartnerInput {
    pub id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub document: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
}

fn partners(connection: &Connection, profile_id: i64) -> Result<Vec<ErpPartner>, String> {
    let mut statement = connection
        .prepare("SELECT id, name, kind, document, email, phone, notes, active, created_at, updated_at FROM erp_partners WHERE profile_id = ?1 ORDER BY active DESC, name COLLATE NOCASE, id")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(ErpPartner {
                id: row.get(0)?,
                name: row.get(1)?,
                kind: row.get(2)?,
                document: row.get(3)?,
                email: row.get(4)?,
                phone: row.get(5)?,
                notes: row.get(6)?,
                active: row.get::<_, i64>(7)? == 1,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

impl Database {
    pub fn list_erp_partners(&self) -> Result<Vec<ErpPartner>, String> {
        let profile_id = ensure_business(self)?;
        partners(&self.connection, profile_id)
    }

    pub fn save_erp_partner(&mut self, input: ErpPartnerInput) -> Result<Vec<ErpPartner>, String> {
        let profile_id = ensure_business(self)?;
        if let Some(id) = input.id {
            validate_id(id)?;
        }
        let name = normalized_name(&input.name)?;
        let kind = normalize_partner_kind(&input.kind)?;
        let document = optional_field(input.document, 40, "Documento")?;
        let email = optional_field(input.email, 200, "E-mail")?;
        let phone = optional_field(input.phone, 40, "Telefone")?;
        let notes = optional_field(input.notes, 500, "Observações")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        if let Some(id) = input.id {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_partners WHERE id=?1 AND profile_id=?2)",
                    params![id, profile_id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if !exists {
                return Err("Cliente/fornecedor não encontrado. Atualize a lista.".into());
            }
        }
        let duplicate: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM erp_partners WHERE profile_id=?1 AND lower(name)=lower(?2) AND (?3 IS NULL OR id != ?3))",
                params![profile_id, name, input.id],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        if duplicate {
            return Err("Já existe um cliente/fornecedor com esse nome.".into());
        }
        if let Some(id) = input.id {
            tx.execute(
                "UPDATE erp_partners SET name=?1, kind=?2, document=?3, email=?4, phone=?5, notes=?6, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?7 AND profile_id=?8",
                params![name, kind, document, email, phone, notes, id, profile_id],
            )
            .map_err(storage_error)?;
        } else {
            tx.execute(
                "INSERT INTO erp_partners(profile_id, name, kind, document, email, phone, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![profile_id, name, kind, document, email, phone, notes],
            )
            .map_err(storage_error)?;
        }
        let result = partners(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn set_erp_partner_active(
        &mut self,
        id: i64,
        active: bool,
    ) -> Result<Vec<ErpPartner>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "UPDATE erp_partners SET active=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                params![active, id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Cliente/fornecedor não encontrado. Atualize a lista.".into());
        }
        let result = partners(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn delete_erp_partner(&mut self, id: i64) -> Result<Vec<ErpPartner>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "DELETE FROM erp_partners WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Cliente/fornecedor não encontrado. Atualize a lista.".into());
        }
        let result = partners(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }
}

// ---------------------------------------------------------------------------
// Produtos e Estoque
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpProduct {
    pub id: i64,
    pub name: String,
    pub sku: Option<String>,
    pub unit: String,
    pub sale_price: i64,
    pub cost_price: i64,
    pub stock_quantity: String,
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErpProductInput {
    pub id: Option<i64>,
    pub name: String,
    pub sku: Option<String>,
    pub unit: String,
    pub sale_price: i64,
    pub cost_price: i64,
}

pub(super) fn products(
    connection: &Connection,
    profile_id: i64,
) -> Result<Vec<ErpProduct>, String> {
    let mut statement = connection
        .prepare("SELECT id, name, sku, unit, sale_price, cost_price, stock_quantity, active, created_at, updated_at FROM erp_products WHERE profile_id = ?1 ORDER BY active DESC, name COLLATE NOCASE, id")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(ErpProduct {
                id: row.get(0)?,
                name: row.get(1)?,
                sku: row.get(2)?,
                unit: row.get(3)?,
                sale_price: row.get(4)?,
                cost_price: row.get(5)?,
                stock_quantity: format_stock_quantity(row.get(6)?),
                active: row.get::<_, i64>(7)? == 1,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpStockMovement {
    pub id: i64,
    pub product_id: i64,
    pub product_name: String,
    pub kind: String,
    pub quantity: String,
    pub date: String,
    pub description: String,
    pub created_at: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErpStockMovementInput {
    pub product_id: i64,
    pub kind: String,
    pub quantity: String,
    pub date: String,
    pub description: String,
}

fn stock_movements(
    connection: &Connection,
    profile_id: i64,
) -> Result<Vec<ErpStockMovement>, String> {
    let mut statement = connection
        .prepare("SELECT m.id, m.product_id, p.name, m.kind, m.quantity, m.date, m.description, m.created_at FROM erp_stock_movements m JOIN erp_products p ON p.id = m.product_id WHERE m.profile_id = ?1 ORDER BY m.date DESC, m.id DESC")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(ErpStockMovement {
                id: row.get(0)?,
                product_id: row.get(1)?,
                product_name: row.get(2)?,
                kind: row.get(3)?,
                quantity: format_stock_quantity(row.get(4)?),
                date: row.get(5)?,
                description: row.get(6)?,
                created_at: row.get(7)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

impl Database {
    pub fn list_erp_products(&self) -> Result<Vec<ErpProduct>, String> {
        let profile_id = ensure_business(self)?;
        products(&self.connection, profile_id)
    }

    pub fn save_erp_product(&mut self, input: ErpProductInput) -> Result<Vec<ErpProduct>, String> {
        let profile_id = ensure_business(self)?;
        if let Some(id) = input.id {
            validate_id(id)?;
        }
        let name = normalized_name(&input.name)?;
        let sku = optional_field(input.sku, 60, "SKU")?;
        let unit = {
            let unit = input.unit.trim();
            if unit.is_empty() {
                "un".to_owned()
            } else if unit.chars().count() > 12 || unit.chars().any(char::is_control) {
                return Err("Unidade: use até 12 caracteres.".into());
            } else {
                unit.to_owned()
            }
        };
        validate_money(input.sale_price, "Preço de venda")?;
        validate_money(input.cost_price, "Preço de custo")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        if let Some(id) = input.id {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_products WHERE id=?1 AND profile_id=?2)",
                    params![id, profile_id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if !exists {
                return Err("Produto não encontrado. Atualize a lista.".into());
            }
        }
        let duplicate: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM erp_products WHERE profile_id=?1 AND lower(name)=lower(?2) AND (?3 IS NULL OR id != ?3))",
                params![profile_id, name, input.id],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        if duplicate {
            return Err("Já existe um produto com esse nome.".into());
        }
        if let Some(sku) = sku.as_deref() {
            let sku_duplicate: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_products WHERE profile_id=?1 AND sku IS NOT NULL AND trim(sku)!='' AND lower(trim(sku))=lower(trim(?2)) AND (?3 IS NULL OR id!=?3))",
                    params![profile_id, sku, input.id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if sku_duplicate {
                return Err("Já existe um produto com esse SKU.".into());
            }
        }
        if let Some(id) = input.id {
            tx.execute(
                "UPDATE erp_products SET name=?1, sku=?2, unit=?3, sale_price=?4, cost_price=?5, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?6 AND profile_id=?7",
                params![name, sku, unit, input.sale_price, input.cost_price, id, profile_id],
            )
            .map_err(storage_error)?;
        } else {
            tx.execute(
                "INSERT INTO erp_products(profile_id, name, sku, unit, sale_price, cost_price) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![profile_id, name, sku, unit, input.sale_price, input.cost_price],
            )
            .map_err(storage_error)?;
        }
        let result = products(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn set_erp_product_active(
        &mut self,
        id: i64,
        active: bool,
    ) -> Result<Vec<ErpProduct>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "UPDATE erp_products SET active=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                params![active, id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Produto não encontrado. Atualize a lista.".into());
        }
        let result = products(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn delete_erp_product(&mut self, id: i64) -> Result<Vec<ErpProduct>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "DELETE FROM erp_products WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Produto não encontrado. Atualize a lista.".into());
        }
        let result = products(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn list_erp_stock_movements(&self) -> Result<Vec<ErpStockMovement>, String> {
        let profile_id = ensure_business(self)?;
        stock_movements(&self.connection, profile_id)
    }

    pub fn add_erp_stock_movement(
        &mut self,
        input: ErpStockMovementInput,
    ) -> Result<Vec<ErpStockMovement>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(input.product_id)?;
        let kind = match input.kind.trim() {
            "in" => "in",
            "out" => "out",
            "adjustment" => "adjustment",
            _ => return Err("Tipo de movimentação inválido. Use in, out ou adjustment.".into()),
        };
        let quantity = parse_stock_quantity(&input.quantity)?;
        if kind != "adjustment" && quantity == 0 {
            return Err("Informe uma quantidade maior que zero.".into());
        }
        let date = validate_date(&input.date, "Movimentação")?;
        let description = optional_field(
            if input.description.trim().is_empty() {
                None
            } else {
                Some(input.description)
            },
            200,
            "Descrição",
        )?
        .unwrap_or_default();
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let current: i64 = tx
            .query_row(
                "SELECT stock_quantity FROM erp_products WHERE id=?1 AND profile_id=?2",
                params![input.product_id, profile_id],
                |row| row.get(0),
            )
            .map_err(|_| "Produto não encontrado. Atualize a lista.".to_string())?;
        let next = match kind {
            "in" => current
                .checked_add(quantity)
                .filter(|value| *value <= MAX_STOCK_QUANTITY)
                .ok_or("Estoque resultante excede o limite.")?,
            "out" => {
                if current < quantity {
                    return Err("Estoque insuficiente para esta saída.".into());
                }
                current - quantity
            }
            _ => quantity,
        };
        tx.execute(
            "INSERT INTO erp_stock_movements(profile_id, product_id, kind, quantity, date, description) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![profile_id, input.product_id, kind, quantity, date, description],
        )
        .map_err(storage_error)?;
        tx.execute(
            "UPDATE erp_products SET stock_quantity=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
            params![next, input.product_id, profile_id],
        )
        .map_err(storage_error)?;
        let result = stock_movements(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }
}

// ---------------------------------------------------------------------------
// Vendas e Compras
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpSale {
    pub id: i64,
    pub partner_id: Option<i64>,
    pub partner_name: Option<String>,
    pub product_id: Option<i64>,
    pub product_name: Option<String>,
    pub description: String,
    pub quantity: i64,
    pub unit_price: i64,
    pub total: i64,
    pub date: String,
    pub status: String,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErpSaleInput {
    pub id: Option<i64>,
    pub partner_id: Option<i64>,
    pub product_id: Option<i64>,
    pub description: String,
    pub quantity: i64,
    pub unit_price: i64,
    pub date: String,
    pub status: String,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpPurchase {
    pub id: i64,
    pub partner_id: Option<i64>,
    pub partner_name: Option<String>,
    pub product_id: Option<i64>,
    pub product_name: Option<String>,
    pub description: String,
    pub quantity: i64,
    pub unit_price: i64,
    pub total: i64,
    pub date: String,
    pub status: String,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErpPurchaseInput {
    pub id: Option<i64>,
    pub partner_id: Option<i64>,
    pub product_id: Option<i64>,
    pub description: String,
    pub quantity: i64,
    pub unit_price: i64,
    pub date: String,
    pub status: String,
    pub notes: Option<String>,
}

fn sales(connection: &Connection, profile_id: i64) -> Result<Vec<ErpSale>, String> {
    let mut statement = connection
        .prepare("SELECT s.id, s.partner_id, p.name, s.product_id, pr.name, s.description, s.quantity, s.unit_price, s.total, s.date, s.status, s.notes, s.created_at, s.updated_at FROM erp_sales s LEFT JOIN erp_partners p ON p.id = s.partner_id LEFT JOIN erp_products pr ON pr.id = s.product_id WHERE s.profile_id = ?1 ORDER BY s.date DESC, s.id DESC")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(ErpSale {
                id: row.get(0)?,
                partner_id: row.get(1)?,
                partner_name: row.get(2)?,
                product_id: row.get(3)?,
                product_name: row.get(4)?,
                description: row.get(5)?,
                quantity: row.get(6)?,
                unit_price: row.get(7)?,
                total: row.get(8)?,
                date: row.get(9)?,
                status: row.get(10)?,
                notes: row.get(11)?,
                created_at: row.get(12)?,
                updated_at: row.get(13)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

fn purchases(connection: &Connection, profile_id: i64) -> Result<Vec<ErpPurchase>, String> {
    let mut statement = connection
        .prepare("SELECT s.id, s.partner_id, p.name, s.product_id, pr.name, s.description, s.quantity, s.unit_price, s.total, s.date, s.status, s.notes, s.created_at, s.updated_at FROM erp_purchases s LEFT JOIN erp_partners p ON p.id = s.partner_id LEFT JOIN erp_products pr ON pr.id = s.product_id WHERE s.profile_id = ?1 ORDER BY s.date DESC, s.id DESC")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(ErpPurchase {
                id: row.get(0)?,
                partner_id: row.get(1)?,
                partner_name: row.get(2)?,
                product_id: row.get(3)?,
                product_name: row.get(4)?,
                description: row.get(5)?,
                quantity: row.get(6)?,
                unit_price: row.get(7)?,
                total: row.get(8)?,
                date: row.get(9)?,
                status: row.get(10)?,
                notes: row.get(11)?,
                created_at: row.get(12)?,
                updated_at: row.get(13)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

fn validate_reference(
    connection: &Connection,
    table: &str,
    id: Option<i64>,
    profile_id: i64,
    label: &str,
) -> Result<(), String> {
    let Some(id) = id else { return Ok(()) };
    validate_id(id)?;
    let sql = format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?1 AND profile_id=?2)");
    let exists: bool = connection
        .query_row(&sql, params![id, profile_id], |row| row.get(0))
        .map_err(storage_error)?;
    if !exists {
        return Err(format!("{label} não encontrado. Atualize a lista."));
    }
    Ok(())
}

impl Database {
    pub fn list_erp_sales(&self) -> Result<Vec<ErpSale>, String> {
        let profile_id = ensure_business(self)?;
        sales(&self.connection, profile_id)
    }

    pub fn save_erp_sale(&mut self, input: ErpSaleInput) -> Result<Vec<ErpSale>, String> {
        let profile_id = ensure_business(self)?;
        if let Some(id) = input.id {
            validate_id(id)?;
        }
        let description = required_text(&input.description, 200, "Descrição")?;
        validate_quantity(input.quantity, "Quantidade")?;
        validate_money(input.unit_price, "Valor unitário")?;
        let total = compute_total(input.quantity, input.unit_price)?;
        let date = validate_date(&input.date, "Venda")?;
        let status = normalize_status(&input.status, &["open", "paid", "cancelled"], "venda")?;
        let notes = optional_field(input.notes, 500, "Observações")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        validate_reference(&tx, "erp_partners", input.partner_id, profile_id, "Cliente")?;
        validate_reference(&tx, "erp_products", input.product_id, profile_id, "Produto")?;
        if let Some(id) = input.id {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_sales WHERE id=?1 AND profile_id=?2)",
                    params![id, profile_id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if !exists {
                return Err("Venda não encontrada. Atualize a lista.".into());
            }
            tx.execute(
                "UPDATE erp_sales SET partner_id=?1, product_id=?2, description=?3, quantity=?4, unit_price=?5, total=?6, date=?7, status=?8, notes=?9, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?10 AND profile_id=?11",
                params![
                    input.partner_id,
                    input.product_id,
                    description,
                    input.quantity,
                    input.unit_price,
                    total,
                    date,
                    status,
                    notes,
                    id,
                    profile_id
                ],
            )
            .map_err(storage_error)?;
        } else {
            tx.execute(
                "INSERT INTO erp_sales(profile_id, partner_id, product_id, description, quantity, unit_price, total, date, status, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    profile_id,
                    input.partner_id,
                    input.product_id,
                    description,
                    input.quantity,
                    input.unit_price,
                    total,
                    date,
                    status,
                    notes
                ],
            )
            .map_err(storage_error)?;
        }
        let result = sales(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn set_erp_sale_status(&mut self, id: i64, status: String) -> Result<Vec<ErpSale>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let status = normalize_status(&status, &["open", "paid", "cancelled"], "venda")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "UPDATE erp_sales SET status=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                params![status, id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Venda não encontrada. Atualize a lista.".into());
        }
        let result = sales(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn delete_erp_sale(&mut self, id: i64) -> Result<Vec<ErpSale>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "DELETE FROM erp_sales WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Venda não encontrada. Atualize a lista.".into());
        }
        let result = sales(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn list_erp_purchases(&self) -> Result<Vec<ErpPurchase>, String> {
        let profile_id = ensure_business(self)?;
        purchases(&self.connection, profile_id)
    }

    pub fn save_erp_purchase(
        &mut self,
        input: ErpPurchaseInput,
    ) -> Result<Vec<ErpPurchase>, String> {
        let profile_id = ensure_business(self)?;
        if let Some(id) = input.id {
            validate_id(id)?;
        }
        let description = required_text(&input.description, 200, "Descrição")?;
        validate_quantity(input.quantity, "Quantidade")?;
        validate_money(input.unit_price, "Valor unitário")?;
        let total = compute_total(input.quantity, input.unit_price)?;
        let date = validate_date(&input.date, "Compra")?;
        let status = normalize_status(&input.status, &["open", "paid", "cancelled"], "compra")?;
        let notes = optional_field(input.notes, 500, "Observações")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        validate_reference(
            &tx,
            "erp_partners",
            input.partner_id,
            profile_id,
            "Fornecedor",
        )?;
        validate_reference(&tx, "erp_products", input.product_id, profile_id, "Produto")?;
        if let Some(id) = input.id {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_purchases WHERE id=?1 AND profile_id=?2)",
                    params![id, profile_id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if !exists {
                return Err("Compra não encontrada. Atualize a lista.".into());
            }
            tx.execute(
                "UPDATE erp_purchases SET partner_id=?1, product_id=?2, description=?3, quantity=?4, unit_price=?5, total=?6, date=?7, status=?8, notes=?9, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?10 AND profile_id=?11",
                params![
                    input.partner_id,
                    input.product_id,
                    description,
                    input.quantity,
                    input.unit_price,
                    total,
                    date,
                    status,
                    notes,
                    id,
                    profile_id
                ],
            )
            .map_err(storage_error)?;
        } else {
            tx.execute(
                "INSERT INTO erp_purchases(profile_id, partner_id, product_id, description, quantity, unit_price, total, date, status, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    profile_id,
                    input.partner_id,
                    input.product_id,
                    description,
                    input.quantity,
                    input.unit_price,
                    total,
                    date,
                    status,
                    notes
                ],
            )
            .map_err(storage_error)?;
        }
        let result = purchases(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn set_erp_purchase_status(
        &mut self,
        id: i64,
        status: String,
    ) -> Result<Vec<ErpPurchase>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let status = normalize_status(&status, &["open", "paid", "cancelled"], "compra")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "UPDATE erp_purchases SET status=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                params![status, id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Compra não encontrada. Atualize a lista.".into());
        }
        let result = purchases(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn delete_erp_purchase(&mut self, id: i64) -> Result<Vec<ErpPurchase>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "DELETE FROM erp_purchases WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Compra não encontrada. Atualize a lista.".into());
        }
        let result = purchases(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }
}

// ---------------------------------------------------------------------------
// NF-e
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpNfe {
    pub id: i64,
    pub sale_id: Option<i64>,
    pub sale_description: Option<String>,
    pub partner_id: Option<i64>,
    pub partner_name: Option<String>,
    pub number: String,
    pub series: String,
    pub access_key: Option<String>,
    pub status: String,
    pub amount: i64,
    pub issued_at: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErpNfeInput {
    pub id: Option<i64>,
    pub sale_id: Option<i64>,
    pub partner_id: Option<i64>,
    pub number: String,
    pub series: String,
    pub access_key: Option<String>,
    pub status: String,
    pub amount: i64,
    pub issued_at: Option<String>,
    pub notes: Option<String>,
}

pub(super) fn nfes(connection: &Connection, profile_id: i64) -> Result<Vec<ErpNfe>, String> {
    let mut statement = connection
        .prepare("SELECT n.id, n.sale_id, s.description, n.partner_id, p.name, n.number, n.series, n.access_key, n.status, n.amount, n.issued_at, n.notes, n.created_at, n.updated_at FROM erp_nfe n LEFT JOIN erp_sales s ON s.id = n.sale_id LEFT JOIN erp_partners p ON p.id = n.partner_id WHERE n.profile_id = ?1 ORDER BY n.id DESC")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(ErpNfe {
                id: row.get(0)?,
                sale_id: row.get(1)?,
                sale_description: row.get(2)?,
                partner_id: row.get(3)?,
                partner_name: row.get(4)?,
                number: row.get(5)?,
                series: row.get(6)?,
                access_key: row.get(7)?,
                status: row.get(8)?,
                amount: row.get(9)?,
                issued_at: row.get(10)?,
                notes: row.get(11)?,
                created_at: row.get(12)?,
                updated_at: row.get(13)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

impl Database {
    pub fn list_erp_nfe(&self) -> Result<Vec<ErpNfe>, String> {
        let profile_id = ensure_business(self)?;
        nfes(&self.connection, profile_id)
    }

    pub fn save_erp_nfe(&mut self, input: ErpNfeInput) -> Result<Vec<ErpNfe>, String> {
        let profile_id = ensure_business(self)?;
        if let Some(id) = input.id {
            validate_id(id)?;
        }
        let number = input.number.trim().to_string();
        let series = input.series.trim().to_string();
        if number.chars().count() > 30 || series.chars().count() > 10 {
            return Err("Número ou série da NF-e muito longos.".into());
        }
        let access_key = normalize_access_key(input.access_key.as_deref())?;
        let status = normalize_status(&input.status, &["draft", "issued", "cancelled"], "NF-e")?;
        validate_money(input.amount, "Valor da NF-e")?;
        let issued_at = optional_date(input.issued_at, "Emissão")?;
        let notes = optional_field(input.notes, 500, "Observações")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        validate_reference(&tx, "erp_sales", input.sale_id, profile_id, "Venda")?;
        validate_reference(
            &tx,
            "erp_partners",
            input.partner_id,
            profile_id,
            "Cliente/Fornecedor",
        )?;
        if let Some(key) = access_key.as_deref() {
            let key_duplicate: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_nfe WHERE profile_id=?1 AND access_key=?2 AND (?3 IS NULL OR id!=?3))",
                    params![profile_id, key, input.id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if key_duplicate {
                return Err("Já existe uma NF-e com essa chave de acesso.".into());
            }
        }
        if let Some(id) = input.id {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_nfe WHERE id=?1 AND profile_id=?2)",
                    params![id, profile_id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if !exists {
                return Err("NF-e não encontrada. Atualize a lista.".into());
            }
            tx.execute(
                "UPDATE erp_nfe SET sale_id=?1, partner_id=?2, number=?3, series=?4, access_key=?5, status=?6, amount=?7, issued_at=?8, notes=?9, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?10 AND profile_id=?11",
                params![
                    input.sale_id,
                    input.partner_id,
                    number,
                    series,
                    access_key,
                    status,
                    input.amount,
                    issued_at,
                    notes,
                    id,
                    profile_id
                ],
            )
            .map_err(storage_error)?;
        } else {
            tx.execute(
                "INSERT INTO erp_nfe(profile_id, sale_id, partner_id, number, series, access_key, status, amount, issued_at, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    profile_id,
                    input.sale_id,
                    input.partner_id,
                    number,
                    series,
                    access_key,
                    status,
                    input.amount,
                    issued_at,
                    notes
                ],
            )
            .map_err(storage_error)?;
        }
        let result = nfes(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn set_erp_nfe_status(&mut self, id: i64, status: String) -> Result<Vec<ErpNfe>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let status = normalize_status(&status, &["draft", "issued", "cancelled"], "NF-e")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "UPDATE erp_nfe SET status=?1, issued_at=CASE WHEN ?1='issued' AND issued_at IS NULL THEN date('now') ELSE issued_at END, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                params![status, id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("NF-e não encontrada. Atualize a lista.".into());
        }
        let result = nfes(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn delete_erp_nfe(&mut self, id: i64) -> Result<Vec<ErpNfe>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "DELETE FROM erp_nfe WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("NF-e não encontrada. Atualize a lista.".into());
        }
        let result = nfes(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }
}

// ---------------------------------------------------------------------------
// Cobranças
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErpBilling {
    pub id: i64,
    pub partner_id: Option<i64>,
    pub partner_name: Option<String>,
    pub sale_id: Option<i64>,
    pub sale_description: Option<String>,
    pub description: String,
    pub amount: i64,
    pub due_date: String,
    pub status: String,
    pub paid_at: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErpBillingInput {
    pub id: Option<i64>,
    pub partner_id: Option<i64>,
    pub sale_id: Option<i64>,
    pub description: String,
    pub amount: i64,
    pub due_date: String,
    pub status: String,
    pub notes: Option<String>,
}

fn billings(connection: &Connection, profile_id: i64) -> Result<Vec<ErpBilling>, String> {
    let mut statement = connection
        .prepare("SELECT b.id, b.partner_id, p.name, b.sale_id, s.description, b.description, b.amount, b.due_date, b.status, b.paid_at, b.notes, b.created_at, b.updated_at FROM erp_billings b LEFT JOIN erp_partners p ON p.id = b.partner_id LEFT JOIN erp_sales s ON s.id = b.sale_id WHERE b.profile_id = ?1 ORDER BY b.due_date, b.id")
        .map_err(storage_error)?;
    let rows = statement
        .query_map([profile_id], |row| {
            Ok(ErpBilling {
                id: row.get(0)?,
                partner_id: row.get(1)?,
                partner_name: row.get(2)?,
                sale_id: row.get(3)?,
                sale_description: row.get(4)?,
                description: row.get(5)?,
                amount: row.get(6)?,
                due_date: row.get(7)?,
                status: row.get(8)?,
                paid_at: row.get(9)?,
                notes: row.get(10)?,
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

impl Database {
    pub fn list_erp_billings(&self) -> Result<Vec<ErpBilling>, String> {
        let profile_id = ensure_business(self)?;
        billings(&self.connection, profile_id)
    }

    pub fn save_erp_billing(&mut self, input: ErpBillingInput) -> Result<Vec<ErpBilling>, String> {
        let profile_id = ensure_business(self)?;
        if let Some(id) = input.id {
            validate_id(id)?;
        }
        let description = required_text(&input.description, 200, "Descrição")?;
        validate_money(input.amount, "Valor")?;
        let due_date = validate_date(&input.due_date, "Vencimento")?;
        let status =
            normalize_status(&input.status, &["pending", "paid", "cancelled"], "cobrança")?;
        let notes = optional_field(input.notes, 500, "Observações")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        validate_reference(&tx, "erp_partners", input.partner_id, profile_id, "Cliente")?;
        validate_reference(&tx, "erp_sales", input.sale_id, profile_id, "Venda")?;
        if let Some(id) = input.id {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM erp_billings WHERE id=?1 AND profile_id=?2)",
                    params![id, profile_id],
                    |row| row.get(0),
                )
                .map_err(storage_error)?;
            if !exists {
                return Err("Cobrança não encontrada. Atualize a lista.".into());
            }
            tx.execute(
                "UPDATE erp_billings SET partner_id=?1, sale_id=?2, description=?3, amount=?4, due_date=?5, status=?6, paid_at=CASE WHEN ?6='paid' THEN COALESCE(paid_at, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ELSE NULL END, notes=?7, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?8 AND profile_id=?9",
                params![
                    input.partner_id,
                    input.sale_id,
                    description,
                    input.amount,
                    due_date,
                    status,
                    notes,
                    id,
                    profile_id
                ],
            )
            .map_err(storage_error)?;
        } else {
            tx.execute(
                "INSERT INTO erp_billings(profile_id, partner_id, sale_id, description, amount, due_date, status, paid_at, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, CASE WHEN ?7='paid' THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') ELSE NULL END, ?8)",
                params![
                    profile_id,
                    input.partner_id,
                    input.sale_id,
                    description,
                    input.amount,
                    due_date,
                    status,
                    notes
                ],
            )
            .map_err(storage_error)?;
        }
        let result = billings(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn set_erp_billing_status(
        &mut self,
        id: i64,
        status: String,
    ) -> Result<Vec<ErpBilling>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let status = normalize_status(&status, &["pending", "paid", "cancelled"], "cobrança")?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "UPDATE erp_billings SET status=?1, paid_at=CASE WHEN ?1='paid' THEN COALESCE(paid_at, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ELSE NULL END, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2 AND profile_id=?3",
                params![status, id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Cobrança não encontrada. Atualize a lista.".into());
        }
        let result = billings(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }

    pub fn delete_erp_billing(&mut self, id: i64) -> Result<Vec<ErpBilling>, String> {
        let profile_id = ensure_business(self)?;
        validate_id(id)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        let changed = tx
            .execute(
                "DELETE FROM erp_billings WHERE id=?1 AND profile_id=?2",
                params![id, profile_id],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err("Cobrança não encontrada. Atualize a lista.".into());
        }
        let result = billings(&tx, profile_id)?;
        tx.commit().map_err(storage_error)?;
        Ok(result)
    }
}
