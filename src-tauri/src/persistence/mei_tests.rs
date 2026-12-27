use super::{
    auth::ProfileInput,
    mei::{CompanyProfileInput, MeiTransactionInput},
    Database,
};
use crate::domain::{AccountInput, CategoryInput};
use crate::persistence::transactions::Movement;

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

fn movement(
    description: &str,
    amount: i64,
    kind: &str,
    date: &str,
    account_id: i64,
    category_id: Option<i64>,
) -> Movement {
    Movement {
        id: None,
        description: description.into(),
        amount,
        kind: kind.into(),
        date: date.into(),
        account_id,
        destination_account_id: None,
        destination_invoice_id: None,
        category_id,
        status: "posted".into(),
        notes: None,
        details: None,
    }
}

fn transaction_id(db: &Database, description: &str) -> i64 {
    db.list_transactions()
        .unwrap()
        .into_iter()
        .find(|t| t.description == description)
        .unwrap()
        .id
        .unwrap()
}

#[test]
fn company_profile_requires_business_profile_and_saves_mei_data() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(&dir.path().join("db.sqlite3")).unwrap();
    assert!(db.company_profile().unwrap_err().contains("perfil Empresa"));
    assert!(db
        .mei_report("2026-12".into())
        .unwrap_err()
        .contains("perfil Empresa"));

    let business = db
        .create_profile(ProfileInput {
            name: "Empresa".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(business.id).unwrap();
    let empty = db.company_profile().unwrap();
    assert_eq!(empty.document, None);
    assert_eq!(empty.legal_name, None);
    assert_eq!(empty.city, None);

    let saved = db
        .save_company_profile(CompanyProfileInput {
            document: "12.345.678/0001-90".into(),
            legal_name: "Maria Souza".into(),
            city: "São Paulo/SP".into(),
        })
        .unwrap();
    assert_eq!(saved.document.as_deref(), Some("12.345.678/0001-90"));
    assert_eq!(saved.legal_name.as_deref(), Some("Maria Souza"));
    assert_eq!(saved.city.as_deref(), Some("São Paulo/SP"));
    let loaded = db.company_profile().unwrap();
    assert_eq!(loaded.document, saved.document);

    // Campos vazios viram NULL.
    let cleared = db
        .save_company_profile(CompanyProfileInput {
            document: "   ".into(),
            legal_name: "".into(),
            city: "".into(),
        })
        .unwrap();
    assert_eq!(cleared.document, None);
    assert_eq!(cleared.legal_name, None);
    assert_eq!(cleared.city, None);
}

#[test]
fn mei_report_aggregates_income_by_activity_and_document() {
    let (_dir, mut db) = business_db();
    db.save_account(AccountInput {
        id: None,
        name: "Conta Empresa".into(),
        kind: "checking".into(),
        initial_balance: 0,
    })
    .unwrap();
    db.save_category(CategoryInput {
        id: None,
        name: "Vendas".into(),
        kind: "income".into(),
        parent_id: None,
        icon: "bag".into(),
    })
    .unwrap();
    db.save_category(CategoryInput {
        id: None,
        name: "Despesas".into(),
        kind: "expense".into(),
        parent_id: None,
        icon: "tag".into(),
    })
    .unwrap();
    let account_id = db.list_accounts().unwrap()[0].id;
    let income_category = db
        .list_categories()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Vendas")
        .unwrap()
        .id;
    let expense_category = db
        .list_categories()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Despesas")
        .unwrap()
        .id;

    db.save_transaction(movement(
        "Receita 1",
        10_000,
        "income",
        "2026-12-05",
        account_id,
        Some(income_category),
    ))
    .unwrap();
    db.save_transaction(movement(
        "Receita 2",
        5_000,
        "income",
        "2026-12-10",
        account_id,
        None,
    ))
    .unwrap();
    db.save_transaction(movement(
        "Receita 3",
        2_000,
        "income",
        "2026-12-11",
        account_id,
        Some(income_category),
    ))
    .unwrap();
    // Outro mês e despesa não entram.
    db.save_transaction(movement(
        "Receita novembro",
        7_000,
        "income",
        "2026-11-30",
        account_id,
        Some(income_category),
    ))
    .unwrap();
    db.save_transaction(movement(
        "Despesa",
        3_000,
        "expense",
        "2026-12-05",
        account_id,
        Some(expense_category),
    ))
    .unwrap();

    // Sem classificação: todas as receitas do mês caem em serviços sem documento.
    let report = db.mei_report("2026-12".into()).unwrap();
    assert_eq!(report.period_label, "12/2026");
    assert_eq!(report.transactions.len(), 3);
    assert_eq!(report.unclassified_count, 3);
    assert_eq!(report.totals.revenda_sem_doc, 0);
    assert_eq!(report.totals.servicos_sem_doc, 17_000);
    assert_eq!(report.totals.total, 17_000);

    // Categoria "Vendas" como comércio: 2 receitas vão para revenda sem documento.
    let categories = db
        .set_mei_category_activity(income_category, Some("commerce".into()))
        .unwrap();
    let category = categories.iter().find(|c| c.id == income_category).unwrap();
    assert_eq!(category.activity.as_deref(), Some("commerce"));
    let report = db.mei_report("2026-12".into()).unwrap();
    assert_eq!(report.unclassified_count, 1);
    assert_eq!(report.totals.revenda_sem_doc, 12_000);
    assert_eq!(report.totals.servicos_sem_doc, 5_000);
    assert_eq!(report.totals.total, 17_000);
    assert!(report
        .transactions
        .iter()
        .filter(|t| t.category_id == Some(income_category))
        .all(|t| t.activity_from_category && t.resolved_activity == "commerce"));

    // Override na transação: Receita 2 (sem categoria) vira indústria COM documento.
    let second = transaction_id(&db, "Receita 2");
    let report = db
        .save_mei_transaction(MeiTransactionInput {
            transaction_id: second,
            activity: "industry".into(),
            doc_issued: true,
        })
        .unwrap();
    assert_eq!(report.unclassified_count, 0);
    assert_eq!(report.totals.industria_com_doc, 5_000);
    assert_eq!(report.totals.servicos_sem_doc, 0);
    assert_eq!(report.totals.total, 17_000);
    let row = report
        .transactions
        .iter()
        .find(|t| t.transaction_id == second)
        .unwrap();
    assert_eq!(row.resolved_activity, "industry");
    assert!(row.doc_issued);
    assert!(!row.activity_from_category);

    // Receita 1: comércio COM documento (override de documento na transação).
    let first = transaction_id(&db, "Receita 1");
    let report = db
        .save_mei_transaction(MeiTransactionInput {
            transaction_id: first,
            activity: "commerce".into(),
            doc_issued: true,
        })
        .unwrap();
    assert_eq!(report.totals.revenda_com_doc, 10_000);
    assert_eq!(report.totals.revenda_sem_doc, 2_000);
    assert_eq!(report.totals.total, 17_000);

    // Validações
    assert!(db
        .mei_report("12/2026".into())
        .unwrap_err()
        .contains("Mês inválido"));
    assert!(db
        .mei_report("2026-13".into())
        .unwrap_err()
        .contains("Mês inválido"));
    assert!(db
        .save_mei_transaction(MeiTransactionInput {
            transaction_id: first,
            activity: "unknown".into(),
            doc_issued: false,
        })
        .unwrap_err()
        .contains("Atividade MEI inválida"));
    let expense_id = transaction_id(&db, "Despesa");
    assert!(db
        .save_mei_transaction(MeiTransactionInput {
            transaction_id: expense_id,
            activity: "services".into(),
            doc_issued: false,
        })
        .unwrap_err()
        .contains("Receita não encontrada"));
    assert!(db
        .set_mei_category_activity(expense_category, Some("services".into()))
        .unwrap_err()
        .contains("Categoria de receita não encontrada"));
}

#[test]
fn mei_report_is_isolated_between_business_profiles() {
    let (_dir, mut db) = business_db();
    let first = db.list_profiles().unwrap()[0].id;
    db.save_company_profile(CompanyProfileInput {
        document: "11.111.111/0001-11".into(),
        legal_name: "Empresa 1".into(),
        city: "Curitiba/PR".into(),
    })
    .unwrap();

    let second = db
        .create_profile(ProfileInput {
            name: "Empresa 2".into(),
            kind: "business".into(),
        })
        .unwrap();
    db.set_active_profile(second.id).unwrap();
    let report = db.mei_report("2026-12".into()).unwrap();
    assert_eq!(report.company.document, None);
    assert!(report.transactions.is_empty());
    assert_eq!(report.totals.total, 0);

    db.set_active_profile(first).unwrap();
    let report = db.mei_report("2026-12".into()).unwrap();
    assert_eq!(
        report.company.document.as_deref(),
        Some("11.111.111/0001-11")
    );

    db.set_active_profile(1).unwrap();
    assert!(db
        .mei_report("2026-12".into())
        .unwrap_err()
        .contains("perfil Empresa"));
}
