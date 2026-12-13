//! Business do MEI: favorecidos, catálogo, faturas e horas — domínio puro.
//!
//! Quantidades/horas são inteiros em **milésimos** (qty_milli = 1500 ⇒ 1,5),
//! nunca ponto flutuante. O total da linha é `qty × preço` arredondado
//! HALF_UP para centavos inteiros (paridade com o domínio Python).

use crate::date::IsoDate;
use crate::error::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};

/// Converte texto decimal (`"1,5"`, `"2"`, `"0.25"`) para milésimos inteiros.
pub fn parse_qty_milli(text: &str) -> Result<i64, String> {
    let cleaned = text.trim().replace(',', ".");
    if cleaned.is_empty() {
        return Err("quantidade inválida".to_string());
    }
    let (negative, body) = match cleaned.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start_matches(['-', '+'])),
        None => (false, cleaned.trim_start_matches(['-', '+'])),
    };
    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    if (int_part.is_empty() && frac_part.is_empty())
        || !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
        || body.matches('.').count() > 1
    {
        return Err(format!("quantidade inválida: {text:?}"));
    }
    let int_value: i64 = if int_part.is_empty() {
        0
    } else {
        int_part
            .parse()
            .map_err(|_| "quantidade inválida".to_string())?
    };
    let mut frac_milli: i64 = 0;
    let mut chars = frac_part.chars();
    for place in [100i64, 10, 1] {
        if let Some(d) = chars.next() {
            frac_milli += d.to_digit(10).ok_or("quantidade inválida")? as i64 * place;
        }
    }
    let mut total = int_value * 1000 + frac_milli;
    if let Some(round_digit) = chars.next() {
        if round_digit >= '5' {
            total += 1;
        }
    }
    Ok(if negative { -total } else { total })
}

/// Milésimos → texto decimal enxuto (`1500` ⇒ `"1.5"`, `2000` ⇒ `"2"`).
pub fn format_qty_milli(value: i64) -> String {
    let negative = value < 0;
    let abs = value.unsigned_abs();
    let int_part = abs / 1000;
    let frac = abs % 1000;
    let sign = if negative { "-" } else { "" };
    if frac == 0 {
        format!("{sign}{int_part}")
    } else {
        let frac_text = format!("{frac:03}").trim_end_matches('0').to_string();
        format!("{sign}{int_part}.{frac_text}")
    }
}

/// Total da linha em centavos: `qty_milli × unit_price / 1000`, HALF_UP.
pub fn line_total_cents(qty_milli: i64, unit_price_cents: i64) -> i64 {
    let numerator = i128::from(qty_milli) * i128::from(unit_price_cents);
    if numerator >= 0 {
        ((numerator + 500) / 1000) as i64
    } else {
        -(((-numerator + 500) / 1000) as i64)
    }
}

fn invalid_field(campo: &'static str, valor: String) -> CoreError {
    CoreError::InvalidField { campo, valor }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favorecido {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    /// customer | supplier | both
    #[serde(default = "default_supplier")]
    pub kind: String,
    #[serde(default)]
    pub document: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default = "default_true")]
    pub active: bool,
    #[serde(default)]
    pub payment_terms_days: i64,
    /// Centavos.
    #[serde(default)]
    pub credit_limit: i64,
}

fn default_supplier() -> String {
    "supplier".to_string()
}
fn default_true() -> bool {
    true
}

impl Favorecido {
    pub fn validate(&self) -> CoreResult<()> {
        if self.name.trim().is_empty() {
            return Err(CoreError::MissingField("nome do favorecido"));
        }
        if !["customer", "supplier", "both"].contains(&self.kind.as_str()) {
            return Err(invalid_field("tipo de favorecido", self.kind.clone()));
        }
        if self.payment_terms_days < 0 {
            return Err(invalid_field(
                "prazo de pagamento",
                self.payment_terms_days.to_string(),
            ));
        }
        if self.credit_limit < 0 {
            return Err(invalid_field(
                "limite de crédito",
                self.credit_limit.to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub name: String,
    /// product | service
    #[serde(default = "default_product")]
    pub kind: String,
    /// Centavos.
    #[serde(default)]
    pub unit_price: i64,
    #[serde(default = "default_unit")]
    pub unit: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tax_code: String,
    // --- dados fiscais para emissão de NF-e/NFS-e (snapshot no item da fatura) ---
    /// CNAE (7 dígitos; principal para NFS-e/serviços).
    #[serde(default)]
    pub cnae_code: String,
    /// Código do serviço no município (NFS-e).
    #[serde(default)]
    pub service_code: String,
    /// Item da LC 116 (ex.: "1.05").
    #[serde(default)]
    pub lc116_item: String,
    /// Código NBS (Nomenclatura Brasileira de Serviços).
    #[serde(default)]
    pub nbs_code: String,
    /// Alíquota ISS em pontos-base (500 = 5,00%).
    #[serde(default)]
    pub iss_rate_bp: i64,
    /// NCM (8 dígitos; produtos/NF-e).
    #[serde(default)]
    pub ncm: String,
    /// CEST (7 dígitos; produtos/NF-e).
    #[serde(default)]
    pub cest: String,
    /// CFOP (4 dígitos; produtos/NF-e).
    #[serde(default)]
    pub cfop: String,
    /// CSOSN (Simples) ou CST (demais regimes), texto livre de até 3 caracteres.
    #[serde(default)]
    pub tax_regime_code: String,
    /// Origem da mercadoria: 0 nacional, 1 estrangeira, 2 nacional com conteúdo importado etc.
    #[serde(default = "default_tax_origin")]
    pub tax_origin: String,
    /// Alíquotas em pontos-base (1800 = 18,00% ICMS).
    #[serde(default)]
    pub icms_rate_bp: i64,
    #[serde(default)]
    pub ipi_rate_bp: i64,
    #[serde(default)]
    pub pis_rate_bp: i64,
    #[serde(default)]
    pub cofins_rate_bp: i64,
    /// GTIN/código de barras (8/12/13/14 dígitos; produtos/NF-e).
    #[serde(default)]
    pub gtin: String,
    /// Código interno do item (cProd na NF-e).
    #[serde(default)]
    pub sku: String,
    /// Exigibilidade do ISS (NFS-e): "1" exigível a "6" suspensão administrativa.
    #[serde(default = "default_iss_exigibility")]
    pub iss_exigibility: String,
    /// Município de incidência do serviço (código IBGE, 7 dígitos; NFS-e).
    #[serde(default)]
    pub service_municipality_code: String,
    /// CST de PIS (2 dígitos) e de COFINS (2 dígitos) — NF-e.
    #[serde(default)]
    pub pis_cst: String,
    #[serde(default)]
    pub cofins_cst: String,
    /// Classificação tributária IBS/CBS (6 dígitos; reforma tributária).
    #[serde(default)]
    pub c_class_trib: String,
    /// Alíquotas IBS/CBS em pontos-base (reforma tributária).
    #[serde(default)]
    pub ibs_rate_bp: i64,
    #[serde(default)]
    pub cbs_rate_bp: i64,
    /// CST do IBS/CBS (3 dígitos; reforma tributária, ex.: "000").
    #[serde(default)]
    pub cst_ibs_cbs: String,
    /// IBS estadual/municipal em pontos-base (split do IBS total).
    #[serde(default)]
    pub ibs_uf_rate_bp: i64,
    #[serde(default)]
    pub ibs_mun_rate_bp: i64,
    /// Redução de base de cálculo do IBS/CBS em pontos-base (pRedBC).
    #[serde(default)]
    pub ibs_cbs_bc_reduction_bp: i64,
    /// Redução de alíquota do IBS/CBS em pontos-base (pRedAliq).
    #[serde(default)]
    pub ibs_cbs_aliquot_reduction_bp: i64,
    /// Código do crédito presumido IBS/CBS (cCredPres) e seu percentual em pontos-base.
    #[serde(default)]
    pub ibs_cbs_presumed_credit_code: String,
    #[serde(default)]
    pub ibs_cbs_presumed_credit_bp: i64,
    /// Estoque em milésimos (só produto).
    #[serde(default)]
    pub stock_qty_milli: i64,
    #[serde(default)]
    pub min_stock_milli: i64,
    #[serde(default = "default_true")]
    pub active: bool,
}

fn default_tax_origin() -> String {
    "0".to_string()
}

fn default_iss_exigibility() -> String {
    "1".to_string()
}

/// Visão fiscal comum a `CatalogItem` e `InvoiceItem` (validação única).
#[derive(Clone, Copy)]
struct FiscalView<'a> {
    cnae_code: &'a str,
    iss_rate_bp: i64,
    ncm: &'a str,
    cest: &'a str,
    cfop: &'a str,
    icms_rate_bp: i64,
    ipi_rate_bp: i64,
    pis_rate_bp: i64,
    cofins_rate_bp: i64,
    gtin: &'a str,
    iss_exigibility: &'a str,
    service_municipality_code: &'a str,
    pis_cst: &'a str,
    cofins_cst: &'a str,
    c_class_trib: &'a str,
    ibs_rate_bp: i64,
    cbs_rate_bp: i64,
    cst_ibs_cbs: &'a str,
    ibs_uf_rate_bp: i64,
    ibs_mun_rate_bp: i64,
    ibs_cbs_bc_reduction_bp: i64,
    ibs_cbs_aliquot_reduction_bp: i64,
    ibs_cbs_presumed_credit_code: &'a str,
    ibs_cbs_presumed_credit_bp: i64,
}

trait FiscalData {
    fn fiscal_view(&self) -> FiscalView<'_>;
}

macro_rules! fiscal_view_impl {
    ($ty:ty) => {
        impl FiscalData for $ty {
            fn fiscal_view(&self) -> FiscalView<'_> {
                FiscalView {
                    cnae_code: &self.cnae_code,
                    iss_rate_bp: self.iss_rate_bp,
                    ncm: &self.ncm,
                    cest: &self.cest,
                    cfop: &self.cfop,
                    icms_rate_bp: self.icms_rate_bp,
                    ipi_rate_bp: self.ipi_rate_bp,
                    pis_rate_bp: self.pis_rate_bp,
                    cofins_rate_bp: self.cofins_rate_bp,
                    gtin: &self.gtin,
                    iss_exigibility: &self.iss_exigibility,
                    service_municipality_code: &self.service_municipality_code,
                    pis_cst: &self.pis_cst,
                    cofins_cst: &self.cofins_cst,
                    c_class_trib: &self.c_class_trib,
                    ibs_rate_bp: self.ibs_rate_bp,
                    cbs_rate_bp: self.cbs_rate_bp,
                    cst_ibs_cbs: &self.cst_ibs_cbs,
                    ibs_uf_rate_bp: self.ibs_uf_rate_bp,
                    ibs_mun_rate_bp: self.ibs_mun_rate_bp,
                    ibs_cbs_bc_reduction_bp: self.ibs_cbs_bc_reduction_bp,
                    ibs_cbs_aliquot_reduction_bp: self.ibs_cbs_aliquot_reduction_bp,
                    ibs_cbs_presumed_credit_code: &self.ibs_cbs_presumed_credit_code,
                    ibs_cbs_presumed_credit_bp: self.ibs_cbs_presumed_credit_bp,
                }
            }
        }
    };
}
fiscal_view_impl!(CatalogItem);

/// Valida códigos/alíquotas fiscais comuns a CatalogItem e InvoiceItem.
fn validate_fiscal(f: &FiscalView<'_>) -> CoreResult<()> {
    let FiscalView {
        cnae_code,
        iss_rate_bp,
        ncm,
        cest,
        cfop,
        icms_rate_bp,
        ipi_rate_bp,
        pis_rate_bp,
        cofins_rate_bp,
        gtin,
        iss_exigibility,
        service_municipality_code,
        pis_cst,
        cofins_cst,
        c_class_trib,
        ibs_rate_bp,
        cbs_rate_bp,
        cst_ibs_cbs,
        ibs_uf_rate_bp,
        ibs_mun_rate_bp,
        ibs_cbs_bc_reduction_bp,
        ibs_cbs_aliquot_reduction_bp,
        ibs_cbs_presumed_credit_code,
        ibs_cbs_presumed_credit_bp,
    } = *f;
    let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).count();
    let check_code = |value: &str, campo: &'static str, len: usize| -> CoreResult<()> {
        if !value.trim().is_empty() && digits(value) != len {
            return Err(invalid_field(campo, value.to_string()));
        }
        Ok(())
    };
    check_code(cnae_code, "CNAE", 7)?;
    check_code(ncm, "NCM", 8)?;
    check_code(cest, "CEST", 7)?;
    check_code(cfop, "CFOP", 4)?;
    check_code(
        service_municipality_code,
        "município de incidência (IBGE)",
        7,
    )?;
    check_code(pis_cst, "CST do PIS", 2)?;
    check_code(cofins_cst, "CST da COFINS", 2)?;
    check_code(c_class_trib, "classificação tributária IBS/CBS", 6)?;
    check_code(cst_ibs_cbs, "CST do IBS/CBS", 3)?;
    check_code(
        ibs_cbs_presumed_credit_code,
        "código do crédito presumido IBS/CBS",
        3,
    )?;
    if !gtin.trim().is_empty() && ![8, 12, 13, 14].contains(&digits(gtin)) {
        return Err(invalid_field("GTIN", gtin.to_string()));
    }
    if !iss_exigibility.trim().is_empty()
        && !["1", "2", "3", "4", "5", "6"].contains(&iss_exigibility.trim())
    {
        return Err(invalid_field(
            "exigibilidade do ISS",
            iss_exigibility.to_string(),
        ));
    }
    for (campo, rate) in [
        ("alíquota ISS", iss_rate_bp),
        ("alíquota ICMS", icms_rate_bp),
        ("alíquota IPI", ipi_rate_bp),
        ("alíquota PIS", pis_rate_bp),
        ("alíquota COFINS", cofins_rate_bp),
        ("alíquota IBS", ibs_rate_bp),
        ("alíquota CBS", cbs_rate_bp),
        ("alíquota IBS-UF", ibs_uf_rate_bp),
        ("alíquota IBS-Mun", ibs_mun_rate_bp),
        ("redução de base IBS/CBS", ibs_cbs_bc_reduction_bp),
        ("redução de alíquota IBS/CBS", ibs_cbs_aliquot_reduction_bp),
        ("crédito presumido IBS/CBS", ibs_cbs_presumed_credit_bp),
    ] {
        if !(0..=10_000).contains(&rate) {
            return Err(invalid_field(campo, rate.to_string()));
        }
    }
    Ok(())
}

fn default_product() -> String {
    "product".to_string()
}
fn default_unit() -> String {
    "UN".to_string()
}

impl CatalogItem {
    pub fn validate(&self) -> CoreResult<()> {
        if self.name.trim().is_empty() {
            return Err(CoreError::MissingField("nome do item"));
        }
        if !["product", "service"].contains(&self.kind.as_str()) {
            return Err(invalid_field("tipo de item", self.kind.clone()));
        }
        if self.unit_price < 0 {
            return Err(invalid_field("preço unitário", self.unit_price.to_string()));
        }
        validate_fiscal(&self.fiscal_view())
    }

    pub fn low_stock(&self) -> bool {
        self.kind == "product" && self.stock_qty_milli <= self.min_stock_milli
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub description: String,
    pub work_date: IsoDate,
    /// Horas em milésimos (1500 = 1,5h).
    pub hours_milli: i64,
    /// Centavos por hora.
    pub hourly_rate: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorecido_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_center_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invoice_id: Option<i64>,
}

impl TimeEntry {
    pub fn validate(&self) -> CoreResult<()> {
        if self.description.trim().is_empty() {
            return Err(CoreError::MissingField("descrição do apontamento"));
        }
        if !self.work_date.is_valid() {
            return Err(CoreError::InvalidDate(self.work_date.to_string()));
        }
        if self.hours_milli <= 0 {
            return Err(invalid_field("horas", format_qty_milli(self.hours_milli)));
        }
        if self.hourly_rate < 0 {
            return Err(invalid_field("valor-hora", self.hourly_rate.to_string()));
        }
        Ok(())
    }

    pub fn amount_cents(&self) -> i64 {
        line_total_cents(self.hours_milli, self.hourly_rate)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    pub description: String,
    /// Quantidade em milésimos.
    pub qty_milli: i64,
    /// Centavos.
    pub unit_price: i64,
    /// product | service | custom | time
    #[serde(default = "default_custom")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_item_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_entry_id: Option<i64>,
    #[serde(default)]
    pub tax_code: String,
    // --- snapshot fiscal do catálogo na data da fatura ---
    #[serde(default)]
    pub cnae_code: String,
    #[serde(default)]
    pub service_code: String,
    #[serde(default)]
    pub lc116_item: String,
    #[serde(default)]
    pub nbs_code: String,
    #[serde(default)]
    pub iss_rate_bp: i64,
    #[serde(default)]
    pub ncm: String,
    #[serde(default)]
    pub cest: String,
    #[serde(default)]
    pub cfop: String,
    #[serde(default)]
    pub tax_regime_code: String,
    #[serde(default = "default_tax_origin")]
    pub tax_origin: String,
    #[serde(default)]
    pub icms_rate_bp: i64,
    #[serde(default)]
    pub ipi_rate_bp: i64,
    #[serde(default)]
    pub pis_rate_bp: i64,
    #[serde(default)]
    pub cofins_rate_bp: i64,
    /// GTIN/código de barras (8/12/13/14 dígitos; produtos/NF-e).
    #[serde(default)]
    pub gtin: String,
    /// Código interno do item (cProd na NF-e).
    #[serde(default)]
    pub sku: String,
    /// Exigibilidade do ISS (NFS-e): "1" exigível a "6" suspensão administrativa.
    #[serde(default = "default_iss_exigibility")]
    pub iss_exigibility: String,
    /// Município de incidência do serviço (código IBGE, 7 dígitos; NFS-e).
    #[serde(default)]
    pub service_municipality_code: String,
    /// CST de PIS (2 dígitos) e de COFINS (2 dígitos) — NF-e.
    #[serde(default)]
    pub pis_cst: String,
    #[serde(default)]
    pub cofins_cst: String,
    /// Classificação tributária IBS/CBS (6 dígitos; reforma tributária).
    #[serde(default)]
    pub c_class_trib: String,
    /// Alíquotas IBS/CBS em pontos-base (reforma tributária).
    #[serde(default)]
    pub ibs_rate_bp: i64,
    #[serde(default)]
    pub cbs_rate_bp: i64,
    /// CST do IBS/CBS (3 dígitos; reforma tributária, ex.: "000").
    #[serde(default)]
    pub cst_ibs_cbs: String,
    /// IBS estadual/municipal em pontos-base (split do IBS total).
    #[serde(default)]
    pub ibs_uf_rate_bp: i64,
    #[serde(default)]
    pub ibs_mun_rate_bp: i64,
    /// Redução de base de cálculo do IBS/CBS em pontos-base (pRedBC).
    #[serde(default)]
    pub ibs_cbs_bc_reduction_bp: i64,
    /// Redução de alíquota do IBS/CBS em pontos-base (pRedAliq).
    #[serde(default)]
    pub ibs_cbs_aliquot_reduction_bp: i64,
    /// Código do crédito presumido IBS/CBS (cCredPres) e seu percentual em pontos-base.
    #[serde(default)]
    pub ibs_cbs_presumed_credit_code: String,
    #[serde(default)]
    pub ibs_cbs_presumed_credit_bp: i64,
}

fn default_custom() -> String {
    "custom".to_string()
}

fiscal_view_impl!(InvoiceItem);

impl InvoiceItem {
    pub fn validate(&self) -> CoreResult<()> {
        if self.description.trim().is_empty() {
            return Err(CoreError::MissingField("descrição do item"));
        }
        if self.qty_milli <= 0 {
            return Err(invalid_field(
                "quantidade",
                format_qty_milli(self.qty_milli),
            ));
        }
        if self.unit_price < 0 {
            return Err(invalid_field("preço unitário", self.unit_price.to_string()));
        }
        validate_fiscal(&self.fiscal_view())
    }

    pub fn line_total(&self) -> i64 {
        line_total_cents(self.qty_milli, self.unit_price)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorecido_id: Option<i64>,
    #[serde(default)]
    pub issue_date: String,
    #[serde(default)]
    pub due_date: String,
    /// draft | open | partial | paid | cancelled (gravado; partial/paid derivados do título)
    #[serde(default = "default_draft")]
    pub status: String,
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
    #[serde(default)]
    pub items: Vec<InvoiceItem>,
}

fn default_draft() -> String {
    "draft".to_string()
}

impl Invoice {
    pub fn subtotal_amount(&self) -> i64 {
        self.items.iter().map(InvoiceItem::line_total).sum()
    }

    pub fn total_amount(&self) -> i64 {
        (self.subtotal_amount() - self.discount_amount).max(0)
    }

    pub fn validate(&self) -> CoreResult<()> {
        if !["draft", "open", "partial", "paid", "cancelled"].contains(&self.status.as_str()) {
            return Err(invalid_field("status da fatura", self.status.clone()));
        }
        if !self.issue_date.is_empty() && IsoDate::parse(&self.issue_date).is_err() {
            return Err(CoreError::InvalidDate(self.issue_date.clone()));
        }
        if !self.due_date.is_empty() && IsoDate::parse(&self.due_date).is_err() {
            return Err(CoreError::InvalidDate(self.due_date.clone()));
        }
        if self.discount_amount < 0 {
            return Err(invalid_field("desconto", self.discount_amount.to_string()));
        }
        for item in &self.items {
            item.validate()?;
        }
        Ok(())
    }
}

/// Especificação de item na criação da fatura (catálogo, horas ou avulso).
/// Campos fiscais presentes prevalecem sobre o snapshot do catálogo;
/// ausentes/vazios mantêm os dados do catálogo (ou zero no item avulso/horas).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceItemSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_item_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_entry_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Quantidade textual (aceita vírgula ou ponto).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qty: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_price: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default)]
    pub tax_code: String,
    #[serde(default)]
    pub cnae_code: String,
    #[serde(default)]
    pub service_code: String,
    #[serde(default)]
    pub lc116_item: String,
    #[serde(default)]
    pub nbs_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iss_rate_bp: Option<i64>,
    #[serde(default)]
    pub ncm: String,
    #[serde(default)]
    pub cest: String,
    #[serde(default)]
    pub cfop: String,
    #[serde(default)]
    pub tax_regime_code: String,
    #[serde(default)]
    pub tax_origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icms_rate_bp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipi_rate_bp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pis_rate_bp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cofins_rate_bp: Option<i64>,
    #[serde(default)]
    pub gtin: String,
    #[serde(default)]
    pub sku: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iss_exigibility: Option<String>,
    #[serde(default)]
    pub service_municipality_code: String,
    #[serde(default)]
    pub pis_cst: String,
    #[serde(default)]
    pub cofins_cst: String,
    #[serde(default)]
    pub c_class_trib: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ibs_rate_bp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cbs_rate_bp: Option<i64>,
    #[serde(default)]
    pub cst_ibs_cbs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ibs_uf_rate_bp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ibs_mun_rate_bp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ibs_cbs_bc_reduction_bp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ibs_cbs_aliquot_reduction_bp: Option<i64>,
    #[serde(default)]
    pub ibs_cbs_presumed_credit_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ibs_cbs_presumed_credit_bp: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_quantities() {
        assert_eq!(parse_qty_milli("1,5").unwrap(), 1500);
        assert_eq!(parse_qty_milli("2").unwrap(), 2000);
        assert_eq!(parse_qty_milli("0.25").unwrap(), 250);
        assert_eq!(parse_qty_milli("-0.5").unwrap(), -500);
        assert_eq!(format_qty_milli(1500), "1.5");
        assert_eq!(format_qty_milli(2000), "2");
        assert_eq!(format_qty_milli(-250), "-0.25");
        assert!(parse_qty_milli("abc").is_err());
        assert!(parse_qty_milli("").is_err());
    }

    #[test]
    fn line_totals_round_half_up() {
        assert_eq!(line_total_cents(1500, 5000), 7500);
        assert_eq!(line_total_cents(500, 333), 167); // 166,5 -> 167
        assert_eq!(line_total_cents(1000, 10_000), 10_000);
    }

    #[test]
    fn validates_business_entities() {
        let mut fav = Favorecido {
            id: None,
            name: "CLIENTE".to_string(),
            kind: "customer".to_string(),
            document: String::new(),
            phone: String::new(),
            email: String::new(),
            notes: String::new(),
            active: true,
            payment_terms_days: 30,
            credit_limit: 100_000,
        };
        assert!(fav.validate().is_ok());
        fav.kind = "alien".to_string();
        assert!(fav.validate().is_err());

        let item = InvoiceItem {
            id: None,
            description: "Serviço".to_string(),
            qty_milli: 2000,
            unit_price: 5000,
            kind: "service".to_string(),
            catalog_item_id: None,
            time_entry_id: None,
            tax_code: String::new(),
            cnae_code: "6201501".to_string(),
            service_code: String::new(),
            lc116_item: "1.05".to_string(),
            nbs_code: String::new(),
            iss_rate_bp: 500,
            ncm: String::new(),
            cest: String::new(),
            cfop: String::new(),
            tax_regime_code: String::new(),
            tax_origin: "0".to_string(),
            icms_rate_bp: 0,
            ipi_rate_bp: 0,
            pis_rate_bp: 0,
            cofins_rate_bp: 0,
            gtin: "7891234567895".to_string(),
            sku: "SRV-001".to_string(),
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
        };
        let invoice = Invoice {
            id: None,
            favorecido_id: Some(1),
            issue_date: "2026-12-01".to_string(),
            due_date: "2026-12-20".to_string(),
            status: "draft".to_string(),
            account_id: None,
            category_id: None,
            cost_center_id: None,
            notes: String::new(),
            pix_key: String::new(),
            discount_amount: 1000,
            items: vec![item],
        };
        assert_eq!(invoice.subtotal_amount(), 10_000);
        assert_eq!(invoice.total_amount(), 9_000);
        assert!(invoice.validate().is_ok());
    }

    #[test]
    fn time_entry_amount() {
        let entry = TimeEntry {
            id: None,
            description: "Consultoria".to_string(),
            work_date: IsoDate::parse("2026-12-01").unwrap(),
            hours_milli: 1500,
            hourly_rate: 5000,
            favorecido_id: None,
            cost_center_id: None,
            invoice_id: None,
        };
        assert_eq!(entry.amount_cents(), 7500);
        assert!(entry.validate().is_ok());
    }
}
