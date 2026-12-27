-- money26:fk_off_rebuild
-- 0023_card_invoice_payment_transactions.sql
-- Permite transferências cujo destino é uma fatura de cartão de crédito.
-- O pagamento passa a ser a própria transação (sem duplicar o débito na conta).
PRAGMA foreign_keys=OFF;

DROP VIEW IF EXISTS cash_movements;
DROP VIEW IF EXISTS economic_movements;

DROP TRIGGER IF EXISTS category_transactions_type;
DROP TRIGGER IF EXISTS transaction_category_insert;
DROP TRIGGER IF EXISTS transaction_category_update;
DROP TRIGGER IF EXISTS transaction_metadata_insert;
DROP TRIGGER IF EXISTS transaction_metadata_update;
DROP TRIGGER IF EXISTS transaction_search_insert;
DROP TRIGGER IF EXISTS transaction_search_delete;
DROP TRIGGER IF EXISTS transaction_search_update;
DROP TRIGGER IF EXISTS trg_transactions_profile_default;

CREATE TABLE transactions_new (
    id INTEGER PRIMARY KEY,
    description TEXT NOT NULL CHECK (length(trim(description)) BETWEEN 1 AND 240),
    amount INTEGER NOT NULL CHECK (amount BETWEEN 1 AND 9007199254740991),
    type TEXT NOT NULL CHECK (type IN ('income', 'expense', 'transfer')),
    date TEXT NOT NULL CHECK (length(date) = 10 AND date(date, '+0 days') IS date),
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    destination_account_id INTEGER REFERENCES accounts(id) ON DELETE RESTRICT,
    category_id INTEGER REFERENCES categories(id) ON DELETE RESTRICT,
    status TEXT NOT NULL CHECK (status IN ('posted', 'pending', 'scheduled')),
    notes TEXT,
    recurrence_id INTEGER REFERENCES recurrences(id) ON DELETE RESTRICT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    method_id INTEGER REFERENCES financial_metadata(id),
    merchant_id INTEGER REFERENCES financial_metadata(id),
    channel TEXT CHECK(channel IN ('in_person','online')),
    intermediary_id INTEGER REFERENCES financial_metadata(id),
    profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE,
    destination_invoice_id INTEGER REFERENCES card_invoices(id) ON DELETE RESTRICT,
    CHECK (
        (type = 'transfer' AND category_id IS NULL AND (
            (destination_account_id IS NOT NULL AND destination_account_id != account_id AND destination_invoice_id IS NULL)
            OR (destination_invoice_id IS NOT NULL AND destination_account_id IS NULL)
        ))
        OR (type IN ('income', 'expense') AND destination_account_id IS NULL AND destination_invoice_id IS NULL)
    )
) STRICT;

INSERT INTO transactions_new(id,description,amount,type,date,account_id,destination_account_id,category_id,status,notes,recurrence_id,created_at,updated_at,method_id,merchant_id,channel,intermediary_id,profile_id)
SELECT id,description,amount,type,date,account_id,destination_account_id,category_id,status,notes,recurrence_id,created_at,updated_at,method_id,merchant_id,channel,intermediary_id,profile_id FROM transactions;

DROP TABLE transactions;
ALTER TABLE transactions_new RENAME TO transactions;

CREATE INDEX idx_transactions_account_date ON transactions(account_id, date);
CREATE INDEX idx_transactions_destination_date ON transactions(destination_account_id, date);
CREATE INDEX idx_transactions_date ON transactions(date);
CREATE INDEX idx_transactions_category_date ON transactions(category_id, date);
CREATE INDEX idx_transactions_recurrence ON transactions(recurrence_id);
CREATE INDEX transactions_method ON transactions(method_id);
CREATE INDEX transactions_merchant ON transactions(merchant_id);
CREATE INDEX transactions_intermediary ON transactions(intermediary_id);
CREATE INDEX idx_transactions_profile ON transactions(profile_id, date DESC, id DESC);
CREATE INDEX idx_transactions_destination_invoice ON transactions(destination_invoice_id, status);

CREATE TRIGGER transaction_category_insert BEFORE INSERT ON transactions
WHEN NEW.category_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM categories WHERE id=NEW.category_id AND type=NEW.type)
BEGIN SELECT RAISE(ABORT, 'Categoria incompatível com o tipo da transação.'); END;
CREATE TRIGGER transaction_category_update BEFORE UPDATE OF category_id,type ON transactions
WHEN NEW.category_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM categories WHERE id=NEW.category_id AND type=NEW.type)
BEGIN SELECT RAISE(ABORT, 'Categoria incompatível com o tipo da transação.'); END;

CREATE TRIGGER transaction_metadata_insert BEFORE INSERT ON transactions BEGIN
 SELECT CASE WHEN (NEW.method_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.method_id AND kind='method')) OR (NEW.merchant_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.merchant_id AND kind='merchant')) OR (NEW.intermediary_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.intermediary_id AND kind='intermediary')) THEN RAISE(ABORT,'Referência de metadado incompatível') END;
END;
CREATE TRIGGER transaction_metadata_update BEFORE UPDATE OF method_id,merchant_id,intermediary_id ON transactions BEGIN
 SELECT CASE WHEN (NEW.method_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.method_id AND kind='method')) OR (NEW.merchant_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.merchant_id AND kind='merchant')) OR (NEW.intermediary_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.intermediary_id AND kind='intermediary')) THEN RAISE(ABORT,'Referência de metadado incompatível') END;
END;

CREATE TRIGGER category_transactions_type BEFORE UPDATE OF type ON categories
WHEN EXISTS (SELECT 1 FROM transactions WHERE category_id=OLD.id AND type!=NEW.type)
BEGIN SELECT RAISE(ABORT, 'Categoria utilizada em transações: o tipo deve ser preservado.'); END;

CREATE TRIGGER transaction_search_insert AFTER INSERT ON transactions BEGIN
 INSERT INTO transaction_search(rowid,description,notes) VALUES(NEW.id,NEW.description,NEW.notes);
END;
CREATE TRIGGER transaction_search_delete AFTER DELETE ON transactions BEGIN
 INSERT INTO transaction_search(transaction_search,rowid,description,notes) VALUES('delete',OLD.id,OLD.description,OLD.notes);
END;
CREATE TRIGGER transaction_search_update AFTER UPDATE OF description,notes,id ON transactions BEGIN
 INSERT INTO transaction_search(transaction_search,rowid,description,notes) VALUES('delete',OLD.id,OLD.description,OLD.notes);
 INSERT INTO transaction_search(rowid,description,notes) VALUES(NEW.id,NEW.description,NEW.notes);
END;

CREATE TRIGGER trg_transactions_profile_default AFTER INSERT ON transactions WHEN NEW.profile_id IS NULL
BEGIN UPDATE transactions SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;

INSERT INTO transaction_search(transaction_search) VALUES('rebuild');

CREATE VIEW cash_movements AS
 SELECT profile_id, CASE WHEN type='transfer' AND destination_invoice_id IS NOT NULL THEN 'invoice_payment' ELSE type END AS type, amount, date, account_id, destination_account_id, category_id FROM transactions WHERE status='posted'
 UNION ALL SELECT profile_id, 'invoice_payment', amount, date, account_id, NULL, NULL FROM invoice_events WHERE kind='payment' AND voided=0;
CREATE VIEW economic_movements AS
 SELECT profile_id, amount, type, date, category_id FROM transactions WHERE status='posted' AND type IN ('income','expense')
 UNION ALL SELECT profile_id, amount, 'expense', date, category_id FROM card_purchases WHERE status='active'
 UNION ALL SELECT e.profile_id, CASE WHEN e.kind='charge' THEN e.amount ELSE -e.amount END, 'expense', e.date, p.category_id
 FROM invoice_events e LEFT JOIN card_purchases p ON p.id=e.purchase_id WHERE e.voided=0 AND e.kind!='payment';
