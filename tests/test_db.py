"""Banco: init, seed, migração legada, repository (CRUD + saldo + filtros)."""

from __future__ import annotations

import sqlite3

import pytest
from sqlalchemy import text

from money99.db.repository import Repository
from money99.db.session import (
    SCHEMA_VERSION,
    connect,
    init_db,
    make_session,
    prepare_database,
)
from money99.domain.account import Account
from money99.domain.transaction import Split, Transaction


def setup_db(tmp_path):
    engine = connect(tmp_path / "test.sqlite")
    init_db(engine)
    return engine, make_session(engine)


def test_init_seeds_categories(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    names = {c.name for c in repo.list_categories()}
    assert "ALIMENTAÇÃO" in names
    assert "SALÁRIO" in names
    assert len(repo.list_categories()) == 12
    assert {c.kind for c in repo.list_categories()} == {"income", "expense"}


def test_account_crud_and_balance(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    account = repo.add_account(Account(name="BANCO", type="bank", initial_balance=100000))
    category = repo.list_categories(kind="expense")[0]

    txn = repo.add_transaction(
        Transaction(date="2026-10-01", account_id=account.id, amount=-2500,
                    description="MERCADO", category_id=category.id)
    )
    assert account.name == "BANCO"
    assert txn.description == "MERCADO"
    assert repo.account_balance(account.id) == 100000 - 2500

    repo.delete_transaction(txn.id)
    assert repo.account_balance(account.id) == 100000


def test_transfer_moves_balance(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    checking = repo.add_account(Account(name="Conta", type="bank", initial_balance=50000))
    savings = repo.add_account(Account(name="Poupança", type="bank", initial_balance=0))

    repo.add_transaction(
        Transaction(date="2026-10-02", account_id=checking.id, amount=-20000,
                    transfer_account_id=savings.id)
    )
    assert repo.account_balance(checking.id) == 30000
    assert repo.account_balance(savings.id) == 20000


def test_future_transactions_not_in_balance(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    checking = repo.add_account(Account(name="Conta", type="bank", initial_balance=50000))
    savings = repo.add_account(Account(name="Poupança", type="bank", initial_balance=0))

    repo.add_transaction(Transaction(
        date="2200-01-01", account_id=checking.id, amount=-7000,
        transfer_account_id=savings.id,
    ))

    balances = repo.account_balances(checking.id)
    assert balances == {"balance": 50000, "future": -7000}
    assert repo.account_balance(checking.id) == 50000
    assert repo.account_future_balance(checking.id) == -7000
    assert repo.account_balances(savings.id) == {"balance": 0, "future": 7000}


def test_delete_account_with_transactions_rejected(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    account = repo.add_account(Account(name="BANCO", type="bank"))
    category = repo.list_categories(kind="expense")[0]
    repo.add_transaction(
        Transaction(date="2026-10-01", account_id=account.id, amount=-100, category_id=category.id)
    )
    try:
        repo.delete_account(account.id)
        raise AssertionError("deveria ter levantado ValueError")
    except ValueError:
        pass


def test_splits_and_category_filter(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    account = repo.add_account(Account(name="BANCO", type="bank", initial_balance=0))
    cats = {c.name: c for c in repo.list_categories(kind="expense")}
    food = cats["ALIMENTAÇÃO"]
    transport = cats["TRANSPORTE"]

    repo.add_transaction(
        Transaction(date="2026-10-05", account_id=account.id, amount=-4500,
                    description="Feira+Uber",
                    splits=[Split(category_id=food.id, amount=-3000),
                            Split(category_id=transport.id, amount=-1500)])
    )
    by_food = repo.list_transactions(category_id=food.id)
    assert len(by_food) == 1
    by_transport = repo.list_transactions(category_id=transport.id)
    assert len(by_transport) == 1
    assert len(repo.list_transactions(category_id=cats["LAZER"].id)) == 0


def test_date_filters(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    account = repo.add_account(Account(name="BANCO", type="bank"))
    cat = repo.list_categories(kind="expense")[0]
    for day in ("2026-09-30", "2026-10-01", "2026-11-01"):
        repo.add_transaction(
            Transaction(date=day, account_id=account.id, amount=-100, category_id=cat.id)
        )
    oct_only = repo.list_transactions(start="2026-10-01", end="2026-10-31")
    assert [t.date for t in oct_only] == ["2026-10-01"]


def test_budget_upsert(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    cat = repo.list_categories(kind="expense")[0]
    repo.set_budget(2026, 10, cat.id, 500000)
    repo.set_budget(2026, 10, cat.id, 550000)
    session.commit()
    rows = repo.list_budget(2026, 10)
    assert len(rows) == 1
    assert rows[0].planned == 550000


def test_legacy_migration_adds_missing_column(tmp_path):
    """Banco antigo (sem coluna 'reconciled') é migrado sem perder dados."""
    db_file = tmp_path / "legacy.sqlite"
    engine = connect(db_file)
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE transactions ("
            "id INTEGER PRIMARY KEY, date VARCHAR(10), description VARCHAR(240),"
            "account_id INTEGER, amount INTEGER, category_id INTEGER,"
            "transfer_account_id INTEGER, notes TEXT)"
        ))
        conn.execute(text(
            "INSERT INTO transactions (date, description, account_id, amount,"
            " category_id, notes) VALUES ('2026-01-15', 'antiga', 1, -999, 1, '')"
        ))
    init_db(engine)
    with engine.connect() as conn:
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(transactions)"))}
        assert "reconciled" in cols
        row = conn.execute(text("SELECT description, amount FROM transactions")).fetchone()
        assert row == ("ANTIGA", -999)
        indexes = {r[1] for r in conn.execute(text("PRAGMA index_list(transactions)"))}
        assert "ix_transactions_profile_description" in indexes


def test_legacy_migration_adds_credit_limit(tmp_path):
    """Banco antigo (accounts sem 'credit_limit') é migrado sem perder dados."""
    db_file = tmp_path / "legacy2.sqlite"
    engine = connect(db_file)
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE accounts ("
            "id INTEGER PRIMARY KEY, name VARCHAR(120), type VARCHAR(20),"
            "initial_balance INTEGER, active BOOLEAN)"
        ))
        conn.execute(text(
            "INSERT INTO accounts (name, type, initial_balance, active)"
            " VALUES ('BANCO', 'bank', 1000, 1)"
        ))
    init_db(engine)
    with engine.connect() as conn:
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(accounts)"))}
        assert "credit_limit" in cols
        row = conn.execute(text("SELECT name, initial_balance FROM accounts")).fetchone()
        assert row == ("BANCO", 1000)


def test_account_credit_limit_persist_and_clear(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    card = repo.add_account(Account(name="Cartão", type="credit", credit_limit=500000))
    assert repo.get_account(card.id).credit_limit == 500000
    # Limite também é aceito em outros tipos de conta (ex.: limite de cheque especial)
    bank = repo.add_account(Account(name="BANCO", type="bank", credit_limit=999))
    assert repo.get_account(bank.id).credit_limit == 999
    # Sem limite informado permanece zerado
    cash = repo.add_account(Account(name="Dinheiro", type="cash"))
    assert repo.get_account(cash.id).credit_limit == 0


def test_migration_backfills_null_credit_limit(tmp_path):
    """Banco cuja coluna credit_limit existe mas com NULL (ADD COLUMN antigo)
    não pode quebrar o carregamento das contas (bug de 500)."""
    db_file = tmp_path / "legacy_null.sqlite"
    engine = connect(db_file)
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE accounts ("
            "id INTEGER PRIMARY KEY, name VARCHAR(120), type VARCHAR(20),"
            "initial_balance INTEGER, active BOOLEAN, credit_limit INTEGER)"
        ))
        conn.execute(text(
            "INSERT INTO accounts (name, type, initial_balance, active, credit_limit)"
            " VALUES ('ITAU', 'bank', 3856, 1, NULL)"
        ))
    init_db(engine)
    repo = Repository(make_session(engine))
    accounts = repo.list_accounts()
    assert accounts[0].credit_limit == 0

    with engine.connect() as conn:
        assert conn.execute(text("SELECT credit_limit FROM accounts")).scalar() == 0


def test_migration_adds_mei_columns(tmp_path):
    """Banco antigo (sem profiles.activity e transactions.doc_issued) é migrado
    e recebe backfill, sem perder dados."""
    db_file = tmp_path / "legacy_mei.sqlite"
    engine = connect(db_file)
    init_db(engine)  # schema atual
    with engine.begin() as conn:
        conn.execute(text("ALTER TABLE profiles DROP COLUMN activity"))
        conn.execute(text("ALTER TABLE transactions DROP COLUMN doc_issued"))
        conn.execute(text(
            "INSERT INTO profiles (name, kind, cnpj, legal_name, trade_name,"
            " opened_on, annual_limit, active)"
            " VALUES ('Antigo', 'business', '', '', '', '', 8100000, 1)"
        ))
        conn.execute(text(
            "INSERT INTO transactions (profile_id, date, description, account_id,"
            " amount, category_id, transfer_account_id, notes, reconciled)"
            " VALUES (1, '2026-01-15', 'antiga', 1, -999, 1, NULL, '', 0)"
        ))
    init_db(engine)  # roda a migração
    with engine.connect() as conn:
        pcols = {r[1] for r in conn.execute(text("PRAGMA table_info(profiles)"))}
        tcols = {r[1] for r in conn.execute(text("PRAGMA table_info(transactions)"))}
        assert "activity" in pcols
        assert "doc_issued" in tcols
        assert conn.execute(
            text("SELECT activity FROM profiles WHERE name = 'ANTIGO'")
        ).scalar() == "servicos"
        assert conn.execute(
            text("SELECT doc_issued FROM transactions WHERE description = 'ANTIGA'")
        ).scalar() == 0


def test_legacy_migration_adds_title_cost_center(tmp_path):
    """Banco antigo (titles sem cost_center_id) é migrado sem perder dados."""
    db_file = tmp_path / "legacy_titles.sqlite"
    engine = connect(db_file)
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE titles ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER, type VARCHAR(12),"
            "description VARCHAR(240), amount INTEGER, due_date VARCHAR(10),"
            "status VARCHAR(12), account_id INTEGER, category_id INTEGER,"
            "favorecido VARCHAR(160), favorecido_id INTEGER, notes TEXT,"
            "paid_date VARCHAR(10), paid_amount INTEGER)"
        ))
        conn.execute(text(
            "INSERT INTO titles (type, description, amount, due_date, status,"
            " favorecido, notes, paid_date, paid_amount)"
            " VALUES ('payable', 'Energia', 25000, '2026-06-10', 'open',"
            " '', '', '', 0)"
        ))
    init_db(engine)  # roda a migração
    with engine.connect() as conn:
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(titles)"))}
        assert "cost_center_id" in cols
        assert {
            "recurrence_id",
            "recurrence_kind",
            "recurrence_interval",
            "installment_no",
            "installment_total",
        } <= cols
        row = conn.execute(
            text(
                "SELECT description, amount, cost_center_id, recurrence_id,"
                " recurrence_kind, recurrence_interval, installment_no,"
                " installment_total FROM titles"
            )
        ).fetchone()
        assert row == ("ENERGIA", 25000, None, "", "", "", 1, 1)


def test_prepare_database_backs_up_legacy_and_sets_version(tmp_path):
    """Banco legado é copiado antes da migração e recebe a versão do schema."""
    db_file = tmp_path / "legacy_prepare.sqlite"
    engine = connect(db_file)
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE accounts (id INTEGER PRIMARY KEY, name VARCHAR(120),"
            " type VARCHAR(20), initial_balance INTEGER, active BOOLEAN)"
        ))
        conn.execute(text(
            "INSERT INTO accounts (name, type, initial_balance, active)"
            " VALUES ('BANCO', 'bank', 1000, 1)"
        ))

    backup = prepare_database(engine, backup_dir=tmp_path / "backups")

    assert backup is not None
    assert backup.name.startswith("money99-")
    assert backup.name.endswith("-pre-migration.sqlite")
    with sqlite3.connect(backup) as conn:
        backup_cols = {r[1] for r in conn.execute("PRAGMA table_info(accounts)")}
        assert "credit_limit" not in backup_cols
        assert conn.execute("SELECT COUNT(*) FROM accounts").fetchone()[0] == 1

    with engine.connect() as conn:
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(accounts)"))}
        assert "credit_limit" in cols
        assert conn.execute(text("PRAGMA user_version")).scalar() == SCHEMA_VERSION


def test_prepare_database_skips_backup_for_current_schema(tmp_path):
    db_file = tmp_path / "current.sqlite"
    engine = connect(db_file)
    init_db(engine)

    backup = prepare_database(engine, backup_dir=tmp_path / "backups")

    assert backup is None
    assert not (tmp_path / "backups").exists()


def test_prepare_database_rejects_corrupt_file(tmp_path):
    db_file = tmp_path / "corrupt.sqlite"
    db_file.write_bytes(b"not a sqlite database")
    engine = connect(db_file)

    with pytest.raises(RuntimeError, match="corrompido|inválido"):
        prepare_database(engine)

    assert db_file.read_bytes() == b"not a sqlite database"


def test_prepare_database_rejects_newer_schema(tmp_path):
    db_file = tmp_path / "future.sqlite"
    engine = connect(db_file)
    init_db(engine)
    with sqlite3.connect(db_file) as conn:
        conn.execute(f"PRAGMA user_version = {SCHEMA_VERSION + 1}")

    with pytest.raises(RuntimeError, match="mais nova"):
        prepare_database(engine)


def test_create_app_backs_up_legacy_database(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    data_dir = tmp_path / "data"
    data_dir.mkdir()
    db_file = data_dir / "money99.sqlite"
    engine = connect(db_file)
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE accounts (id INTEGER PRIMARY KEY, name VARCHAR(120),"
            " type VARCHAR(20), initial_balance INTEGER, active BOOLEAN)"
        ))
        conn.execute(text(
            "INSERT INTO accounts (name, type, initial_balance, active)"
            " VALUES ('BANCO', 'bank', 1000, 1)"
        ))
    engine.dispose()

    from money99.app import create_app

    app = create_app(str(db_file))

    backups = list((data_dir / "backups").glob("money99-*-pre-migration.sqlite"))
    assert len(backups) == 1
    assert app.config["MIGRATION_BACKUP"] == backups[0]


def test_purpose_cycle_crud_and_restart(tmp_path):
    engine, session = setup_db(tmp_path)
    repo = Repository(session)
    assert repo.get_purpose_cycle() is None

    cycle = repo.save_purpose_cycle("meu proposito", "porque sim", start_date="2026-01-01")
    assert cycle.text == "MEU PROPOSITO"
    assert cycle.reason == "PORQUE SIM"
    assert cycle.start_date == "2026-01-01"
    assert repo.get_purpose_cycle().id == cycle.id

    repo.add_purpose_checkin(cycle.id, "2026-01-01", "morning")
    repo.add_purpose_checkin(cycle.id, "2026-01-01", "morning")  # idempotente
    repo.add_purpose_checkin(cycle.id, "2026-01-01", "evening")
    assert len(repo.list_purpose_checkins(cycle.id)) == 2

    updated = repo.save_purpose_cycle("novo", "motivo", start_date="2026-01-01")
    assert updated.text == "NOVO"
    assert repo.get_purpose_cycle().start_date == "2026-01-01"

    restarted = repo.restart_purpose_cycle(start_date="2026-02-01")
    assert restarted.start_date == "2026-02-01"
    assert repo.list_purpose_checkins(cycle.id) == []
    assert repo.delete_purpose_checkin(cycle.id, "2026-01-01", "morning") is False


def test_legacy_database_gets_purpose_tables(tmp_path):
    """Banco anterior (sem tabelas de proposito) e migrado sem perder dados."""
    db_file = tmp_path / "legacy_purpose.sqlite"
    engine = connect(db_file)
    init_db(engine)
    with engine.begin() as conn:
        conn.execute(text("DROP TABLE purpose_checkins"))
        conn.execute(text("DROP TABLE purpose_cycles"))

    init_db(engine)

    with engine.connect() as conn:
        tables = {
            r[0]
            for r in conn.execute(text("SELECT name FROM sqlite_master WHERE type='table'"))
        }
        assert {"purpose_cycles", "purpose_checkins"} <= tables
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(purpose_cycles)"))}
        assert {"profile_id", "text", "reason", "start_date", "created_at"} <= cols
        assert conn.execute(text("PRAGMA user_version")).scalar() == SCHEMA_VERSION


def test_migration_adds_transaction_title_link(tmp_path):
    """Banco antigo sem transactions.title_id e migrado sem perder dados."""
    engine = connect(tmp_path / "legacy_title_link.sqlite")
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE transactions ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER,"
            "date VARCHAR(10), description VARCHAR(240),"
            "account_id INTEGER, amount INTEGER)"
        ))
        conn.execute(text(
            "INSERT INTO transactions (profile_id, date, description, account_id,"
            " amount) VALUES (NULL, '2026-01-15', 'ANTIGA', NULL, -999)"
        ))
    init_db(engine)
    with engine.connect() as conn:
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(transactions)"))}
        assert "title_id" in cols
        row = conn.execute(
            text("SELECT description, title_id FROM transactions")
        ).fetchone()
        assert row == ("ANTIGA", None)


def test_migration_adds_business_columns_and_tables(tmp_path):
    """Banco antigo sem campos Business: migra sem perder favorecidos/títulos."""
    engine = connect(tmp_path / "legacy_business.sqlite")
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE favorecidos ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER, name VARCHAR(160),"
            "kind VARCHAR(12), document VARCHAR(20), phone VARCHAR(40),"
            "email VARCHAR(160), notes TEXT, active BOOLEAN)"
        ))
        conn.execute(text(
            "INSERT INTO favorecidos (profile_id, name, kind) VALUES (NULL, 'ANTIGO', 'customer')"
        ))
        conn.execute(text(
            "CREATE TABLE titles ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER, type VARCHAR(12),"
            "description VARCHAR(240), amount INTEGER, due_date VARCHAR(10),"
            "status VARCHAR(12))"
        ))
        conn.execute(text(
            "INSERT INTO titles (profile_id, type, description, amount, due_date, status)"
            " VALUES (NULL, 'receivable', 'TITULO ANTIGO', 1000, '2026-01-10', 'open')"
        ))
    init_db(engine)
    with engine.connect() as conn:
        fav_cols = {r[1] for r in conn.execute(text("PRAGMA table_info(favorecidos)"))}
        assert {"payment_terms_days", "credit_limit"} <= fav_cols
        row = conn.execute(text(
            "SELECT name, payment_terms_days, credit_limit FROM favorecidos"
        )).fetchone()
        assert row == ("ANTIGO", 0, 0)
        title_cols = {r[1] for r in conn.execute(text("PRAGMA table_info(titles)"))}
        assert "invoice_id" in title_cols
        for table in ("catalog_items", "invoices", "invoice_items", "time_entries"):
            exists = conn.execute(text(
                "SELECT name FROM sqlite_master WHERE type='table' AND name=:t"
            ), {"t": table}).fetchone()
            assert exists is not None, table


def test_migration_adds_card_and_loan_columns(tmp_path):
    """Banco antigo sem campos de cartão/empréstimo nem card_invoices."""
    engine = connect(tmp_path / "legacy_card.sqlite")
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE accounts ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER, name VARCHAR(120),"
            "type VARCHAR(20), initial_balance INTEGER, active BOOLEAN,"
            "credit_limit INTEGER)"
        ))
        conn.execute(text(
            "INSERT INTO accounts (profile_id, name, type, initial_balance)"
            " VALUES (NULL, 'CARTAO ANTIGO', 'credit', -5000)"
        ))
        conn.execute(text(
            "CREATE TABLE titles ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER, type VARCHAR(12),"
            "description VARCHAR(240), amount INTEGER, due_date VARCHAR(10),"
            "status VARCHAR(12))"
        ))
        conn.execute(text(
            "INSERT INTO titles (profile_id, type, description, amount, due_date, status)"
            " VALUES (NULL, 'payable', 'PARCELA ANTIGA', 1000, '2026-01-10', 'open')"
        ))
    init_db(engine)
    with engine.connect() as conn:
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(accounts)"))}
        assert {"closing_day", "due_day", "loan_rate", "loan_min_payment"} <= cols
        row = conn.execute(text(
            "SELECT name, loan_rate, loan_min_payment FROM accounts"
        )).fetchone()
        assert row == ("CARTAO ANTIGO", "", 0)
        title_cols = {r[1] for r in conn.execute(text("PRAGMA table_info(titles)"))}
        assert "card_invoice_id" in title_cols
        exists = conn.execute(text(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='card_invoices'"
        )).fetchone()
        assert exists is not None


def test_migration_creates_investment_tables(tmp_path):
    """Banco pré-Fase 4: init_db cria as tabelas de investimentos."""
    engine = connect(tmp_path / "legacy_invest.sqlite")
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE accounts ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER, name VARCHAR(120),"
            "type VARCHAR(20), initial_balance INTEGER, active BOOLEAN,"
            "credit_limit INTEGER)"
        ))
        conn.execute(text(
            "INSERT INTO accounts (profile_id, name, type) VALUES (NULL, 'BANCO', 'bank')"
        ))
    init_db(engine)
    with engine.connect() as conn:
        for table in ("investment_assets", "investment_events"):
            exists = conn.execute(text(
                "SELECT name FROM sqlite_master WHERE type='table' AND name=:t"
            ), {"t": table}).fetchone()
            assert exists is not None, table
        row = conn.execute(text("SELECT name FROM accounts")).fetchone()
        assert row == ("BANCO",)


def test_migration_adds_reconcile_columns_and_tables(tmp_path):
    """Banco pré-Fase 2: colunas de conciliação + tabelas novas sem perder dados."""
    engine = connect(tmp_path / "legacy_phase2.sqlite")
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE transactions ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER,"
            "date VARCHAR(10), description VARCHAR(240),"
            "account_id INTEGER, amount INTEGER, reconciled BOOLEAN)"
        ))
        conn.execute(text(
            "INSERT INTO transactions (profile_id, date, description, account_id,"
            " amount, reconciled) VALUES (NULL, '2026-01-15', 'ANTIGA', NULL, -999, 1)"
        ))
    init_db(engine)
    with engine.connect() as conn:
        cols = {r[1] for r in conn.execute(text("PRAGMA table_info(transactions)"))}
        assert {"reconciled_at", "reconcile_session_id"} <= cols
        row = conn.execute(text(
            "SELECT description, reconciled_at, reconcile_session_id FROM transactions"
        )).fetchone()
        assert row == ("ANTIGA", "", None)
        for table in ("reconcile_sessions", "scheduled_transactions", "alert_rules"):
            exists = conn.execute(text(
                "SELECT name FROM sqlite_master WHERE type='table' AND name=:t"
            ), {"t": table}).fetchone()
            assert exists is not None, table
