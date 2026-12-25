import sqlite3, os, sys, shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(r"C:\Users\Rogerio\Projetos\gnucash lite\data\money99.sqlite")
OUT = Path(sys.argv[2]) if len(sys.argv) > 2 else ROOT / "money26-importado.sqlite3"

MIGRATIONS = [
    "0001_initial.sql","0002_accounts_categories.sql","0003_transactions.sql","0004_budgets.sql",
    "0005_recurrences_goals.sql","0006_imports.sql","0007_financial_metadata.sql","0008_credit_cards.sql",
    "0009_card_purchases.sql","0010_invoice_events.sql","0011_transaction_search.sql","0012_attachments.sql",
    "0013_planning_class.sql","0014_card_imports.sql","0015_auth_profiles.sql","0016_profile_scope.sql",
    "0017_profile_scope_constraints.sql",
]

ACCOUNT_TYPE = {
    "cash":"wallet","wallet":"wallet","checking":"checking","bank":"checking","savings":"savings",
    "digital":"digital","investment":"investment","credit_card":"other","card":"other","loan":"other","other":"other",
}

def norm_account_type(t):
    return ACCOUNT_TYPE.get((t or "").strip().lower(), "other")

def norm_profile_kind(k):
    return "business" if (k or "").strip().lower() in ("business","mei","company","pj") else "personal"

def main():
    if not SRC.exists():
        print(f"Banco origem não encontrado: {SRC}")
        sys.exit(1)
    if OUT.exists():
        OUT.unlink()
    dst = sqlite3.connect(str(OUT))
    dst.execute("PRAGMA foreign_keys=ON")
    # apply money26 migrations
    dst.execute("CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY CHECK (version > 0), source TEXT NOT NULL, applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))) STRICT")
    for i, name in enumerate(MIGRATIONS, start=1):
        sql = (ROOT / "src-tauri" / "migrations" / name).read_text(encoding="utf-8")
        if sql.startswith("-- money26:fk_off_rebuild"):
            dst.commit()
            dst.execute("PRAGMA foreign_keys=OFF")
            dst.executescript(sql)
            fk = dst.execute("PRAGMA foreign_key_check").fetchall()
            if fk:
                raise SystemExit(f"FK check falhou em {name}: {fk[:5]}")
            dst.execute("PRAGMA foreign_keys=ON")
            dst.execute("INSERT INTO schema_migrations(version,source) VALUES(?,?)", (i, sql))
            dst.commit()
        else:
            dst.executescript(sql)
            dst.execute("INSERT INTO schema_migrations(version,source) VALUES(?,?)", (i, sql))
    dst.commit()

    src = sqlite3.connect(str(SRC))
    src.row_factory = sqlite3.Row

    # profiles
    profiles = src.execute("SELECT id,name,kind,active FROM profiles ORDER BY id").fetchall()
    if not profiles:
        profiles = [{"id":1,"name":"Pessoal","kind":"personal","active":1}]
    # clear seeded/default data and insert real ones
    dst.execute("PRAGMA foreign_keys=OFF")
    for t in ["transaction_search","card_import_entries","import_entries","import_batches","attachments","invoice_events","card_installments","card_invoices","card_purchases","credit_cards","goal_contributions","goals","recurrence_occurrences","recurrence_templates","recurrences","budgets","transactions","financial_metadata","categories","accounts","profiles","app_settings","auth_credentials"]:
        try:
            dst.execute(f"DELETE FROM {t}")
        except Exception:
            pass
    dst.execute("INSERT INTO app_settings(id, currency, locale, date_format, theme, financial_month_start, active_profile_id) VALUES(1,'BRL','pt-BR','dd/MM/yyyy','light',1,NULL)")
    dst.execute("PRAGMA foreign_keys=ON")
    profile_map = {}
    active_set = False
    for p in profiles:
        pid = int(p["id"])
        kind = norm_profile_kind(p["kind"])
        name = (p["name"] or ("Pessoal" if kind=="personal" else "Empresa")).strip() or "Perfil"
        active = 1 if (p["active"] and not active_set) else 0
        if active: active_set = True
        dst.execute("INSERT INTO profiles(id,name,kind,active) VALUES(?,?,?,?)", (pid, name, kind, active))
        profile_map[pid] = pid
    if not active_set:
        dst.execute("UPDATE profiles SET active=1 WHERE id=(SELECT MIN(id) FROM profiles)")
    active_profile = dst.execute("SELECT id FROM profiles WHERE active=1").fetchone()[0]
    dst.execute("UPDATE app_settings SET active_profile_id=? WHERE id=1", (active_profile,))

    # default payment methods per profile
    methods = [
        ('Dinheiro','dinheiro','cash'),('PIX','pix','pix'),('D?bito','d?bito','debit'),('Cr?dito','cr?dito','credit'),
        ('Boleto','boleto','boleto'),('Transfer?ncia','transfer?ncia','transfer'),
        ('D?bito autom?tico','d?bito autom?tico','automatic_debit'),('Outro','outro','other'),
    ]
    for pid in [row[0] for row in dst.execute("SELECT id FROM profiles").fetchall()]:
        for name,name_key,code in methods:
            dst.execute("INSERT INTO financial_metadata(kind,name,name_key,code,active,profile_id) VALUES('method',?,?,?,1,?)", (name,name_key,code,pid))

    def pmap(v):
        if v is None: return active_profile
        return profile_map.get(int(v), active_profile)

    # categories
    cat_map = {}
    for r in src.execute("SELECT id,profile_id,name,kind,parent_id FROM categories ORDER BY id").fetchall():
        kind = "income" if (r["kind"] or "").lower()=="income" else "expense"
        name = (r["name"] or "Categoria").strip()[:120]
        dst.execute("INSERT INTO categories(id,profile_id,name,type,parent_id,icon,active) VALUES(?,?,?,?,?,?,1)",
                    (int(r["id"]), pmap(r["profile_id"]), name, kind, r["parent_id"], "tag"))
        cat_map[int(r["id"])] = (pmap(r["profile_id"]), kind)
    # accounts
    acc_map = {}
    for r in src.execute("SELECT id,profile_id,name,type,initial_balance,active FROM accounts ORDER BY id").fetchall():
        name = (r["name"] or "Conta").strip()[:120]
        dst.execute("INSERT INTO accounts(id,profile_id,name,type,initial_balance,active) VALUES(?,?,?,?,?,?)",
                    (int(r["id"]), pmap(r["profile_id"]), name, norm_account_type(r["type"]), int(r["initial_balance"] or 0), 1 if r["active"] else 0))
        acc_map[int(r["id"])] = pmap(r["profile_id"])

    # transactions
    tx_cols = [r[1] for r in src.execute("PRAGMA table_info(transactions)").fetchall()]
    has_transfer = "transfer_account_id" in tx_cols
    has_reconciled = "reconciled" in tx_cols
    has_notes = "notes" in tx_cols
    has_status = "status" in tx_cols
    q = "SELECT * FROM transactions ORDER BY id"
    for r in src.execute(q).fetchall():
        tid = int(r["id"])
        profile_id = pmap(r["profile_id"]) if "profile_id" in r.keys() else active_profile
        account_id = int(r["account_id"])
        if account_id not in acc_map:
            continue
        amount = int(r["amount"] or 0)
        transfer_to = int(r["transfer_account_id"]) if has_transfer and r["transfer_account_id"] else None
        category_id = int(r["category_id"]) if r["category_id"] else None
        if category_id is not None and category_id not in cat_map:
            category_id = None
        # enforce same-profile/category type
        if category_id is not None:
            cat_profile, cat_kind = cat_map[category_id]
            if cat_profile != profile_id:
                category_id = None
        else:
            cat_kind = None
        desc = (r["description"] or "Lançamento").strip()[:240]
        date = (r["date"] or "2000-01-01")[:10]
        notes = (r["notes"] or "") if has_notes else ""
        if transfer_to and transfer_to in acc_map:
            typ = "transfer"
            category_id = None
            amount_abs = abs(amount)
            if amount_abs == 0: amount_abs = 1
            dst.execute("""INSERT INTO transactions(id,profile_id,description,amount,type,date,account_id,destination_account_id,category_id,status,notes)
                           VALUES(?,?,?,?,?,?,?,?,?,?,?)""",
                        (tid, profile_id, desc, amount_abs, typ, date, account_id, transfer_to, None, "posted", notes))
        else:
            if amount == 0:
                continue
            if amount < 0:
                typ = "expense"
            else:
                typ = "income"
            # if category kind conflicts, drop category
            if category_id is not None and cat_kind != typ:
                category_id = None
            dst.execute("""INSERT INTO transactions(id,profile_id,description,amount,type,date,account_id,destination_account_id,category_id,status,notes)
                           VALUES(?,?,?,?,?,?,?,?,?,?,?)""",
                        (tid, profile_id, desc, abs(amount), typ, date, account_id, None, category_id, "posted", notes))

    # budgets (monthly)
    if "budgets" in [r[0] for r in src.execute("SELECT name FROM sqlite_master WHERE type='table'")]:
        for r in src.execute("SELECT * FROM budgets ORDER BY id").fetchall():
            cid = int(r["category_id"])
            if cid not in cat_map: continue
            profile_id = pmap(r["profile_id"]) if "profile_id" in r.keys() else cat_map[cid][0]
            year = int(r["year"])
            month = int(r["month"])
            planned = int(r["planned"] or 0)
            if planned < 0: planned = 0
            try:
                dst.execute("INSERT OR IGNORE INTO budgets(id,profile_id,category_id,year,month,limit_amount) VALUES(?,?,?,?,?,?)",
                            (int(r["id"]), profile_id, cid, year, month, planned))
            except Exception:
                pass

    dst.commit()
    # basic counts
    counts = {}
    for t in ["profiles","accounts","categories","transactions","budgets"]:
        counts[t] = dst.execute(f"SELECT COUNT(*) FROM {t}").fetchone()[0]
    print("OK - banco compatível gerado em:", OUT)
    print("Contagens:", counts)
    print("Observação: importa núcleo (perfis/contas/categorias/transações/orçamentos). Títulos, faturas ERP, estoque, favorecidos e anexos do Money 2026 não são mapeados para o schema do Money26.")
    src.close(); dst.close()

if __name__ == "__main__":
    main()
