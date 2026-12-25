use super::{auth::ProfileInput, Database};

const SAMPLE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<nfeProc xmlns="http://www.portalfiscal.inf.br/nfe" versao="4.00">
  <NFe>
    <infNFe Id="NFe35261234567890000190550010000001231000001234" versao="4.00">
      <ide>
        <cUF>35</cUF>
        <nNF>123</nNF>
        <serie>1</serie>
        <dhEmi>2026-12-10T10:00:00-03:00</dhEmi>
      </ide>
      <emit>
        <CNPJ>12345678000190</CNPJ>
        <xNome>Fornecedor Exemplo LTDA</xNome>
      </emit>
      <det nItem="1">
        <prod>
          <cProd>SKU-100</cProd>
          <cEAN>7891234567890</cEAN>
          <xProd>Caneca de Porcelana</xProd>
          <NCM>69120000</NCM>
          <CFOP>5102</CFOP>
          <uCom>UN</uCom>
          <qCom>2.0000</qCom>
          <vUnCom>15.5000</vUnCom>
          <vProd>31.00</vProd>
        </prod>
      </det>
      <det nItem="2">
        <prod>
          <cProd>SKU-200</cProd>
          <cEAN>SEM GTIN</cEAN>
          <xProd>Camiseta &amp; Boné</xProd>
          <NCM>61091000</NCM>
          <CFOP>5102</CFOP>
          <uCom>UN</uCom>
          <qCom>3.0000</qCom>
          <vUnCom>20.0000</vUnCom>
          <vProd>60.00</vProd>
        </prod>
      </det>
    </infNFe>
  </NFe>
</nfeProc>"#;

fn business_db() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();
    let business = db
        .create_profile(ProfileInput {
            name: "Empresa".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(business.id).unwrap();
    (dir, db)
}

#[test]
fn imports_products_and_stock_from_nfe_xml() {
    let (_dir, mut db) = business_db();
    let result = db
        .import_nfe_xml_products(SAMPLE_XML.to_string(), true)
        .unwrap();
    assert_eq!(result.issuer_name.as_deref(), Some("Fornecedor Exemplo LTDA"));
    assert_eq!(result.issuer_document.as_deref(), Some("12345678000190"));
    assert_eq!(result.invoice_number.as_deref(), Some("123"));
    assert_eq!(result.series.as_deref(), Some("1"));
    assert_eq!(
        result.access_key.as_deref(),
        Some("35261234567890000190550010000001231000001234")
    );
    assert_eq!(result.created, 2);
    assert_eq!(result.updated, 0);
    assert_eq!(result.unchanged, 0);
    assert_eq!(result.stock_entered, 5);
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].name, "Caneca de Porcelana");
    assert_eq!(result.items[0].code.as_deref(), Some("SKU-100"));
    assert_eq!(result.items[0].quantity, 2);
    assert_eq!(result.items[0].unit_price, 1_550);
    assert_eq!(result.items[0].total, 3_100);
    assert_eq!(result.items[0].action, "created");
    // Entidade XML (&amp;) é decodificada e cEAN "SEM GTIN" é ignorado.
    assert_eq!(result.items[1].name, "Camiseta & Boné");
    assert_eq!(result.items[1].barcode, None);

    let products = db.list_erp_products().unwrap();
    assert_eq!(products.len(), 2);
    let caneca = products.iter().find(|p| p.name == "Caneca de Porcelana").unwrap();
    assert_eq!(caneca.sku.as_deref(), Some("SKU-100"));
    assert_eq!(caneca.cost_price, 1_550);
    assert_eq!(caneca.sale_price, 1_550);
    assert_eq!(caneca.stock_quantity, 2);
    let camiseta = products.iter().find(|p| p.name == "Camiseta & Boné").unwrap();
    assert_eq!(camiseta.stock_quantity, 3);

    let movements = db.list_erp_stock_movements().unwrap();
    assert_eq!(movements.len(), 2);
    assert!(movements.iter().all(|m| m.kind == "in"));
    assert!(movements
        .iter()
        .all(|m| m.description.contains("Importação XML NF-e 123")));
    assert!(movements.iter().all(|m| m.date == "2026-12-10"));
}

#[test]
fn reimport_updates_prices_matches_by_sku_or_name_and_respects_add_stock() {
    let (_dir, mut db) = business_db();
    db.import_nfe_xml_products(SAMPLE_XML.to_string(), true)
        .unwrap();
    let xml_changed = SAMPLE_XML
        .replace("<vUnCom>15.5000</vUnCom>", "<vUnCom>18.0000</vUnCom>")
        .replace("<vProd>31.00</vProd>", "<vProd>36.00</vProd>");
    // Sem entrada de estoque: apenas atualiza preço do produto existente (match por SKU).
    let result = db
        .import_nfe_xml_products(xml_changed, false)
        .unwrap();
    assert_eq!(result.created, 0);
    assert_eq!(result.updated, 1);
    assert_eq!(result.unchanged, 1);
    assert_eq!(result.stock_entered, 0);
    let caneca = db
        .list_erp_products()
        .unwrap()
        .into_iter()
        .find(|p| p.name == "Caneca de Porcelana")
        .unwrap();
    assert_eq!(caneca.cost_price, 1_800);
    // Preço de venda já existente não é sobrescrito.
    assert_eq!(caneca.sale_price, 1_550);
    // Estoque não mudou.
    assert_eq!(caneca.stock_quantity, 2);
    assert_eq!(db.list_erp_stock_movements().unwrap().len(), 2);
}

#[test]
fn import_is_restricted_to_business_profile_and_validates_xml() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();
    // Perfil padrão é Pessoal.
    assert!(db
        .import_nfe_xml_products(SAMPLE_XML.to_string(), true)
        .unwrap_err()
        .contains("perfil Empresa"));

    let business = db
        .create_profile(ProfileInput {
            name: "Empresa".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(business.id).unwrap();
    assert!(db
        .import_nfe_xml_products("<nfeProc><NFe></NFe></nfeProc>".into(), true)
        .unwrap_err()
        .contains("Nenhum produto"));
    assert!(db
        .import_nfe_xml_products("<nfeProc><broken".into(), true)
        .unwrap_err()
        .contains("XML de NF-e inválido"));

    // Isolamento entre perfis Empresa.
    db.import_nfe_xml_products(SAMPLE_XML.to_string(), false)
        .unwrap();
    let second = db
        .create_profile(ProfileInput {
            name: "Empresa 2".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(second.id).unwrap();
    assert!(db.list_erp_products().unwrap().is_empty());
}
