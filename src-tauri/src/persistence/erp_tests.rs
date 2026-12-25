use super::{
    auth::ProfileInput,
    erp::{
        ErpBillingInput, ErpNfeInput, ErpPartnerInput, ErpProductInput, ErpPurchaseInput,
        ErpSaleInput, ErpStockMovementInput,
    },
    Database,
};

fn business_db() -> (tempfile::TempDir, Database, i64) {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();
    let business = db
        .create_profile(ProfileInput {
            name: "Empresa".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(business.id).unwrap();
    (dir, db, business.id)
}

fn partner_input(id: Option<i64>, name: &str) -> ErpPartnerInput {
    ErpPartnerInput {
        id,
        name: name.into(),
        kind: "customer".into(),
        document: Some("12.345.678/0001-90".into()),
        email: Some("contato@empresa.test".into()),
        phone: None,
        notes: None,
    }
}

fn product_input(id: Option<i64>, name: &str) -> ErpProductInput {
    ErpProductInput {
        id,
        name: name.into(),
        sku: Some("SKU-1".into()),
        unit: "un".into(),
        sale_price: 5_000,
        cost_price: 3_000,
    }
}

#[test]
fn erp_is_restricted_to_business_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();
    // Perfil padrão é Pessoal: todos os módulos ERP devem recusar.
    assert!(db
        .list_erp_partners()
        .unwrap_err()
        .contains("perfil Empresa"));
    assert!(db
        .list_erp_products()
        .unwrap_err()
        .contains("perfil Empresa"));
    assert!(db
        .list_erp_stock_movements()
        .unwrap_err()
        .contains("perfil Empresa"));
    assert!(db.list_erp_sales().unwrap_err().contains("perfil Empresa"));
    assert!(db
        .list_erp_purchases()
        .unwrap_err()
        .contains("perfil Empresa"));
    assert!(db.list_erp_nfe().unwrap_err().contains("perfil Empresa"));
    assert!(db
        .list_erp_billings()
        .unwrap_err()
        .contains("perfil Empresa"));
    assert!(db
        .save_erp_partner(partner_input(None, "Cliente"))
        .unwrap_err()
        .contains("perfil Empresa"));
}

#[test]
fn erp_crud_works_in_business_profile() {
    let (_dir, mut db, _id) = business_db();
    assert!(db.list_erp_partners().unwrap().is_empty());

    let saved = db
        .save_erp_partner(partner_input(None, "Cliente A"))
        .unwrap();
    assert_eq!(saved.len(), 1);
    let partner_id = saved[0].id;

    let products = db.save_erp_product(product_input(None, "Caneca")).unwrap();
    assert_eq!(products.len(), 1);
    let product_id = products[0].id;
    assert_eq!(products[0].stock_quantity, "0");

    // Entrada, saída e ajuste de estoque.
    let movements = db
        .add_erp_stock_movement(ErpStockMovementInput {
            product_id,
            kind: "in".into(),
            quantity: "10".into(),
            date: "2026-12-01".into(),
            description: "Compra inicial".into(),
        })
        .unwrap();
    assert_eq!(movements.len(), 1);
    let movements = db
        .add_erp_stock_movement(ErpStockMovementInput {
            product_id,
            kind: "out".into(),
            quantity: "3".into(),
            date: "2026-12-02".into(),
            description: "Venda".into(),
        })
        .unwrap();
    assert_eq!(movements.len(), 2);
    let product = db
        .list_erp_products()
        .unwrap()
        .into_iter()
        .find(|p| p.id == product_id)
        .unwrap();
    assert_eq!(product.stock_quantity, "7");
    let movements = db
        .add_erp_stock_movement(ErpStockMovementInput {
            product_id,
            kind: "adjustment".into(),
            quantity: "5".into(),
            date: "2026-12-03".into(),
            description: "Inventário".into(),
        })
        .unwrap();
    assert_eq!(movements.len(), 3);
    let product = db
        .list_erp_products()
        .unwrap()
        .into_iter()
        .find(|p| p.id == product_id)
        .unwrap();
    assert_eq!(product.stock_quantity, "5");

    // Estoque insuficiente
    assert!(db
        .add_erp_stock_movement(ErpStockMovementInput {
            product_id,
            kind: "out".into(),
            quantity: "99".into(),
            date: "2026-12-03".into(),
            description: "".into(),
        })
        .unwrap_err()
        .contains("insuficiente"));

    // Venda: total calculado no backend = quantidade * valor unitário.
    let sale = db
        .save_erp_sale(ErpSaleInput {
            id: None,
            partner_id: Some(partner_id),
            product_id: Some(product_id),
            description: "Venda de canecas".into(),
            quantity: 4,
            unit_price: 5_000,
            date: "2026-12-05".into(),
            status: "open".into(),
            notes: None,
        })
        .unwrap();
    assert_eq!(sale.len(), 1);
    assert_eq!(sale[0].total, 20_000);
    assert_eq!(sale[0].partner_name.as_deref(), Some("Cliente A"));
    assert_eq!(sale[0].product_name.as_deref(), Some("Caneca"));
    let sale_id = sale[0].id;

    let sale = db.set_erp_sale_status(sale_id, "paid".into()).unwrap();
    assert_eq!(sale[0].status, "paid");

    // Compra
    let purchase = db
        .save_erp_purchase(ErpPurchaseInput {
            id: None,
            partner_id: Some(partner_id),
            product_id: Some(product_id),
            description: "Compra de insumos".into(),
            quantity: 2,
            unit_price: 3_000,
            date: "2026-12-06".into(),
            status: "open".into(),
            notes: None,
        })
        .unwrap();
    assert_eq!(purchase.len(), 1);
    assert_eq!(purchase[0].total, 6_000);

    // NF-e
    let nfe = db
        .save_erp_nfe(ErpNfeInput {
            id: None,
            sale_id: Some(sale_id),
            partner_id: Some(partner_id),
            number: "000001".into(),
            series: "1".into(),
            access_key: Some("35261234567890000190550010000001231000001234".into()),
            status: "draft".into(),
            amount: 20_000,
            issued_at: None,
            notes: None,
        })
        .unwrap();
    assert_eq!(nfe.len(), 1);
    assert_eq!(nfe[0].partner_name.as_deref(), Some("Cliente A"));
    assert_eq!(
        nfe[0].access_key.as_deref(),
        Some("35261234567890000190550010000001231000001234")
    );
    let nfe = db.set_erp_nfe_status(nfe[0].id, "issued".into()).unwrap();
    assert_eq!(nfe[0].status, "issued");
    assert!(nfe[0].issued_at.is_some());

    // A chave de acesso precisa ter os 44 dígitos da NF-e.
    assert!(db
        .save_erp_nfe(ErpNfeInput {
            id: None,
            sale_id: None,
            partner_id: None,
            number: "000002".into(),
            series: "1".into(),
            access_key: Some("12345".into()),
            status: "draft".into(),
            amount: 100,
            issued_at: None,
            notes: None,
        })
        .unwrap_err()
        .contains("44 dígitos"));

    // Cobrança
    let billing = db
        .save_erp_billing(ErpBillingInput {
            id: None,
            partner_id: Some(partner_id),
            sale_id: Some(sale_id),
            description: "Parcela 1".into(),
            amount: 20_000,
            due_date: "2026-12-20".into(),
            status: "pending".into(),
            notes: None,
        })
        .unwrap();
    assert_eq!(billing.len(), 1);
    assert!(billing[0].paid_at.is_none());
    let billing = db
        .set_erp_billing_status(billing[0].id, "paid".into())
        .unwrap();
    assert_eq!(billing[0].status, "paid");
    assert!(billing[0].paid_at.is_some());

    // Validações
    assert!(db
        .save_erp_partner(partner_input(None, "cliente a"))
        .unwrap_err()
        .contains("Já existe"));
    assert!(db
        .save_erp_sale(ErpSaleInput {
            id: None,
            partner_id: Some(partner_id),
            product_id: None,
            description: "Data inválida".into(),
            quantity: 1,
            unit_price: 100,
            date: "05/12/2026".into(),
            status: "open".into(),
            notes: None,
        })
        .unwrap_err()
        .contains("data inválida"));
    assert!(db
        .save_erp_sale(ErpSaleInput {
            id: None,
            partner_id: Some(partner_id),
            product_id: None,
            description: "Status inválido".into(),
            quantity: 1,
            unit_price: 100,
            date: "2026-12-05".into(),
            status: "unknown".into(),
            notes: None,
        })
        .unwrap_err()
        .contains("Status inválido"));

    // Exclusão
    let sales = db.delete_erp_sale(sale_id).unwrap();
    assert!(sales.is_empty());
}

#[test]
fn stock_movements_preserve_decimal_quantities_and_reject_excess_precision() {
    let (_dir, mut db, _id) = business_db();
    let product_id = db.save_erp_product(product_input(None, "Café")).unwrap()[0].id;

    db.add_erp_stock_movement(ErpStockMovementInput {
        product_id,
        kind: "in".into(),
        quantity: "0,125".into(),
        date: "2026-12-01".into(),
        description: "Entrada fracionada".into(),
    })
    .unwrap();
    let product = db.list_erp_products().unwrap().remove(0);
    assert_eq!(product.stock_quantity, "0.125");

    db.add_erp_stock_movement(ErpStockMovementInput {
        product_id,
        kind: "out".into(),
        quantity: "0.0250".into(),
        date: "2026-12-02".into(),
        description: "Saída fracionada".into(),
    })
    .unwrap();
    assert_eq!(db.list_erp_products().unwrap()[0].stock_quantity, "0.1");
    assert!(db
        .add_erp_stock_movement(ErpStockMovementInput {
            product_id,
            kind: "in".into(),
            quantity: "0.00001".into(),
            date: "2026-12-03".into(),
            description: "Precisão excessiva".into(),
        })
        .unwrap_err()
        .contains("quatro casas decimais"));
}

#[test]
fn erp_data_does_not_leak_between_profiles() {
    let (_dir, mut db, _first) = business_db();
    db.save_erp_partner(partner_input(None, "Cliente da Empresa 1"))
        .unwrap();
    db.save_erp_product(product_input(None, "Produto da Empresa 1"))
        .unwrap();
    assert_eq!(db.list_erp_partners().unwrap().len(), 1);

    // Segundo perfil Empresa: começa vazio.
    let second = db
        .create_profile(ProfileInput {
            name: "Empresa 2".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(second.id).unwrap();
    assert!(db.list_erp_partners().unwrap().is_empty());
    assert!(db.list_erp_products().unwrap().is_empty());
    assert!(db.list_erp_sales().unwrap().is_empty());
    // Não consegue editar/excluir registro de outro perfil.
    assert!(db
        .delete_erp_partner(1)
        .unwrap_err()
        .contains("não encontrado"));

    // Volta ao perfil Pessoal: ERP bloqueado.
    db.set_active_profile(1).unwrap();
    assert!(db
        .list_erp_partners()
        .unwrap_err()
        .contains("perfil Empresa"));
}
