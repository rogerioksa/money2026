use super::{auth::ProfileInput, Database};
use crate::domain::{AccountInput, CategoryInput};
use crate::persistence::transactions::Movement;

fn movement(description: &str, amount: i64, account_id: i64, category_id: i64) -> Movement {
    Movement {
        id: None,
        description: description.into(),
        amount,
        kind: "expense".into(),
        date: "2026-10-01".into(),
        account_id,
        destination_account_id: None,
        destination_invoice_id: None,
        category_id: Some(category_id),
        status: "posted".into(),
        notes: None,
        details: None,
    }
}

#[test]
fn personal_and_business_profiles_keep_data_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();

    let profiles = db.list_profiles().unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "Pessoal");
    assert!(profiles[0].active);

    let seeded_categories = db.list_categories().unwrap().len();
    db.save_account(AccountInput {
        id: None,
        name: "Conta Pessoal".into(),
        kind: "checking".into(),
        initial_balance: 10_000,
    })
    .unwrap();
    db.save_category(CategoryInput {
        id: None,
        name: "Mercado".into(),
        kind: "expense".into(),
        parent_id: None,
        icon: "tag".into(),
    })
    .unwrap();
    let personal_account = db
        .list_accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Conta Pessoal")
        .unwrap()
        .id;
    let personal_category = db
        .list_categories()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Mercado")
        .unwrap()
        .id;
    db.save_transaction(movement(
        "Compra pessoal",
        1_000,
        personal_account,
        personal_category,
    ))
    .unwrap();
    assert_eq!(db.list_transactions().unwrap().len(), 1);
    assert_eq!(db.balances().unwrap()[0].cents, "9000");

    let business = db
        .create_profile(ProfileInput {
            name: "Empresa".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(business.id).unwrap();

    assert!(db.list_accounts().unwrap().is_empty());
    assert!(db.list_categories().unwrap().is_empty());
    assert!(db.list_transactions().unwrap().is_empty());
    assert!(db.balances().unwrap().is_empty());

    db.save_account(AccountInput {
        id: None,
        name: "Conta Empresa".into(),
        kind: "checking".into(),
        initial_balance: 50_000,
    })
    .unwrap();
    db.save_category(CategoryInput {
        id: None,
        name: "Fornecedor".into(),
        kind: "expense".into(),
        parent_id: None,
        icon: "tag".into(),
    })
    .unwrap();
    let business_account = db
        .list_accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Conta Empresa")
        .unwrap()
        .id;
    let business_category = db
        .list_categories()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Fornecedor")
        .unwrap()
        .id;
    db.save_transaction(movement(
        "Compra empresa",
        5_000,
        business_account,
        business_category,
    ))
    .unwrap();
    assert_eq!(db.balances().unwrap()[0].cents, "45000");

    // Cross-profile edits must not affect the other profile.
    assert!(db.remove_transaction(personal_account).is_err());
    assert!(db
        .save_transaction(movement(
            "Invasão",
            100,
            personal_account,
            personal_category
        ))
        .is_err());

    db.set_active_profile(profiles[0].id).unwrap();
    assert_eq!(db.list_accounts().unwrap().len(), 1);
    assert_eq!(db.list_accounts().unwrap()[0].name, "Conta Pessoal");
    assert_eq!(db.list_categories().unwrap().len(), seeded_categories + 1);
    assert!(db
        .list_categories()
        .unwrap()
        .iter()
        .any(|c| c.name == "Mercado"));
    assert_eq!(
        db.list_transactions().unwrap()[0].description,
        "Compra pessoal"
    );
    assert_eq!(db.balances().unwrap()[0].cents, "9000");
}
