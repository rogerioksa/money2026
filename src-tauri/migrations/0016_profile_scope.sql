-- 0016_profile_scope.sql (additive: scope data by profile)
ALTER TABLE accounts ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE categories ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE transactions ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE budgets ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE goals ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE recurrences ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE recurrence_templates ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE recurrence_occurrences ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE goal_contributions ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE import_batches ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE import_entries ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE financial_metadata ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE credit_cards ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE card_purchases ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE card_invoices ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE card_installments ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE invoice_events ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE attachments ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;
ALTER TABLE card_import_entries ADD COLUMN profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE;

UPDATE accounts SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE categories SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE transactions SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE budgets SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE goals SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE recurrences SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE recurrence_templates SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE recurrence_occurrences SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE goal_contributions SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE import_batches SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE import_entries SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE financial_metadata SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE credit_cards SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE card_purchases SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE card_invoices SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE card_installments SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE invoice_events SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE attachments SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;
UPDATE card_import_entries SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1) WHERE profile_id IS NULL;

DROP VIEW IF EXISTS cash_movements;
DROP VIEW IF EXISTS economic_movements;
CREATE VIEW economic_movements AS
 SELECT profile_id, amount, type, date, category_id FROM transactions WHERE status='posted' AND type IN ('income','expense')
 UNION ALL SELECT profile_id, amount, 'expense', date, category_id FROM card_purchases WHERE status='active'
 UNION ALL SELECT e.profile_id, CASE WHEN e.kind='charge' THEN e.amount ELSE -e.amount END, 'expense', e.date, p.category_id
 FROM invoice_events e LEFT JOIN card_purchases p ON p.id=e.purchase_id WHERE e.voided=0 AND e.kind!='payment';
CREATE VIEW cash_movements AS
 SELECT profile_id, type, amount, date, account_id, destination_account_id, category_id FROM transactions WHERE status='posted'
 UNION ALL SELECT profile_id, 'invoice_payment', amount, date, account_id, NULL, NULL FROM invoice_events WHERE kind='payment' AND voided=0;

CREATE INDEX IF NOT EXISTS idx_accounts_profile ON accounts(profile_id);
CREATE INDEX IF NOT EXISTS idx_categories_profile ON categories(profile_id);
CREATE INDEX IF NOT EXISTS idx_transactions_profile ON transactions(profile_id, date DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_budgets_profile ON budgets(profile_id, month, category_id);
CREATE INDEX IF NOT EXISTS idx_goals_profile ON goals(profile_id);
CREATE INDEX IF NOT EXISTS idx_recurrences_profile ON recurrences(profile_id);
CREATE INDEX IF NOT EXISTS idx_recurrence_templates_profile ON recurrence_templates(profile_id);
CREATE INDEX IF NOT EXISTS idx_recurrence_occurrences_profile ON recurrence_occurrences(profile_id);
CREATE INDEX IF NOT EXISTS idx_goal_contributions_profile ON goal_contributions(profile_id);
CREATE INDEX IF NOT EXISTS idx_import_batches_profile ON import_batches(profile_id);
CREATE INDEX IF NOT EXISTS idx_import_entries_profile ON import_entries(profile_id);
CREATE INDEX IF NOT EXISTS idx_financial_metadata_profile ON financial_metadata(profile_id, kind, name_key);
CREATE INDEX IF NOT EXISTS idx_credit_cards_profile ON credit_cards(profile_id);
CREATE INDEX IF NOT EXISTS idx_card_purchases_profile ON card_purchases(profile_id);
CREATE INDEX IF NOT EXISTS idx_card_invoices_profile ON card_invoices(profile_id, card_id, month);
CREATE INDEX IF NOT EXISTS idx_card_installments_profile ON card_installments(profile_id);
CREATE INDEX IF NOT EXISTS idx_invoice_events_profile ON invoice_events(profile_id);
CREATE INDEX IF NOT EXISTS idx_attachments_profile ON attachments(profile_id, transaction_id, purchase_id);
CREATE INDEX IF NOT EXISTS idx_card_import_entries_profile ON card_import_entries(profile_id);

-- Default profile_id for rows inserted without explicit profile (legacy/tests/internal SQL)
CREATE TRIGGER IF NOT EXISTS trg_accounts_profile_default AFTER INSERT ON accounts WHEN NEW.profile_id IS NULL
BEGIN UPDATE accounts SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_categories_profile_default AFTER INSERT ON categories WHEN NEW.profile_id IS NULL
BEGIN UPDATE categories SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_transactions_profile_default AFTER INSERT ON transactions WHEN NEW.profile_id IS NULL
BEGIN UPDATE transactions SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_budgets_profile_default AFTER INSERT ON budgets WHEN NEW.profile_id IS NULL
BEGIN UPDATE budgets SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_goals_profile_default AFTER INSERT ON goals WHEN NEW.profile_id IS NULL
BEGIN UPDATE goals SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_recurrences_profile_default AFTER INSERT ON recurrences WHEN NEW.profile_id IS NULL
BEGIN UPDATE recurrences SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_recurrence_templates_profile_default AFTER INSERT ON recurrence_templates WHEN NEW.profile_id IS NULL
BEGIN UPDATE recurrence_templates SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE recurrence_id = NEW.recurrence_id; END;
CREATE TRIGGER IF NOT EXISTS trg_recurrence_occurrences_profile_default AFTER INSERT ON recurrence_occurrences WHEN NEW.profile_id IS NULL
BEGIN UPDATE recurrence_occurrences SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE recurrence_id = NEW.recurrence_id AND occurrence_date = NEW.occurrence_date; END;
CREATE TRIGGER IF NOT EXISTS trg_goal_contributions_profile_default AFTER INSERT ON goal_contributions WHEN NEW.profile_id IS NULL
BEGIN UPDATE goal_contributions SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_import_batches_profile_default AFTER INSERT ON import_batches WHEN NEW.profile_id IS NULL
BEGIN UPDATE import_batches SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE request_id = NEW.request_id; END;
CREATE TRIGGER IF NOT EXISTS trg_import_entries_profile_default AFTER INSERT ON import_entries WHEN NEW.profile_id IS NULL
BEGIN UPDATE import_entries SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_financial_metadata_profile_default AFTER INSERT ON financial_metadata WHEN NEW.profile_id IS NULL
BEGIN UPDATE financial_metadata SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_credit_cards_profile_default AFTER INSERT ON credit_cards WHEN NEW.profile_id IS NULL
BEGIN UPDATE credit_cards SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_purchases_profile_default AFTER INSERT ON card_purchases WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_purchases SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_invoices_profile_default AFTER INSERT ON card_invoices WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_invoices SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_installments_profile_default AFTER INSERT ON card_installments WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_installments SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_invoice_events_profile_default AFTER INSERT ON invoice_events WHEN NEW.profile_id IS NULL
BEGIN UPDATE invoice_events SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_attachments_profile_default AFTER INSERT ON attachments WHEN NEW.profile_id IS NULL
BEGIN UPDATE attachments SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_import_entries_profile_default AFTER INSERT ON card_import_entries WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_import_entries SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
