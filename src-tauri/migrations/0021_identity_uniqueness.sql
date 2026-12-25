-- 0021_identity_uniqueness.sql
-- Unifica o perfil ativo em profiles.active e impede cadastros duplicados
-- mesmo quando a gravação não passa pelas validações da camada Rust.

UPDATE profiles
SET active = 1,
    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
WHERE id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id = 1), 1)
  AND NOT EXISTS (SELECT 1 FROM profiles WHERE active = 1);

DROP TRIGGER IF EXISTS trg_accounts_profile_default;
DROP TRIGGER IF EXISTS trg_categories_profile_default;
DROP TRIGGER IF EXISTS trg_transactions_profile_default;
DROP TRIGGER IF EXISTS trg_budgets_profile_default;
DROP TRIGGER IF EXISTS trg_goals_profile_default;
DROP TRIGGER IF EXISTS trg_recurrences_profile_default;
DROP TRIGGER IF EXISTS trg_recurrence_templates_profile_default;
DROP TRIGGER IF EXISTS trg_recurrence_occurrences_profile_default;
DROP TRIGGER IF EXISTS trg_goal_contributions_profile_default;
DROP TRIGGER IF EXISTS trg_import_batches_profile_default;
DROP TRIGGER IF EXISTS trg_import_entries_profile_default;
DROP TRIGGER IF EXISTS trg_financial_metadata_profile_default;
DROP TRIGGER IF EXISTS trg_credit_cards_profile_default;
DROP TRIGGER IF EXISTS trg_card_purchases_profile_default;
DROP TRIGGER IF EXISTS trg_card_invoices_profile_default;
DROP TRIGGER IF EXISTS trg_card_installments_profile_default;
DROP TRIGGER IF EXISTS trg_invoice_events_profile_default;
DROP TRIGGER IF EXISTS trg_attachments_profile_default;
DROP TRIGGER IF EXISTS trg_card_import_entries_profile_default;

-- profiles.active passa a ser a única fonte de verdade do perfil ativo.
CREATE TABLE app_settings_new (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    currency TEXT NOT NULL DEFAULT 'BRL' CHECK (length(currency) = 3),
    locale TEXT NOT NULL DEFAULT 'pt-BR' CHECK (length(trim(locale)) > 0),
    date_format TEXT NOT NULL DEFAULT 'dd/MM/yyyy' CHECK (date_format IN ('dd/MM/yyyy', 'MM/dd/yyyy', 'yyyy-MM-dd')),
    theme TEXT NOT NULL DEFAULT 'system' CHECK (theme IN ('light', 'dark', 'system')),
    financial_month_start INTEGER NOT NULL DEFAULT 1 CHECK (financial_month_start BETWEEN 1 AND 28)
) STRICT;
INSERT INTO app_settings_new(id, currency, locale, date_format, theme, financial_month_start)
SELECT id, currency, locale, date_format, theme, financial_month_start FROM app_settings;
DROP TABLE app_settings;
ALTER TABLE app_settings_new RENAME TO app_settings;

-- Default de profile_id para inserções internas/legadas sem profile explícito.
CREATE TRIGGER IF NOT EXISTS trg_accounts_profile_default AFTER INSERT ON accounts WHEN NEW.profile_id IS NULL
BEGIN UPDATE accounts SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_categories_profile_default AFTER INSERT ON categories WHEN NEW.profile_id IS NULL
BEGIN UPDATE categories SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_transactions_profile_default AFTER INSERT ON transactions WHEN NEW.profile_id IS NULL
BEGIN UPDATE transactions SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_budgets_profile_default AFTER INSERT ON budgets WHEN NEW.profile_id IS NULL
BEGIN UPDATE budgets SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_goals_profile_default AFTER INSERT ON goals WHEN NEW.profile_id IS NULL
BEGIN UPDATE goals SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_recurrences_profile_default AFTER INSERT ON recurrences WHEN NEW.profile_id IS NULL
BEGIN UPDATE recurrences SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_recurrence_templates_profile_default AFTER INSERT ON recurrence_templates WHEN NEW.profile_id IS NULL
BEGIN UPDATE recurrence_templates SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE recurrence_id = NEW.recurrence_id; END;
CREATE TRIGGER IF NOT EXISTS trg_recurrence_occurrences_profile_default AFTER INSERT ON recurrence_occurrences WHEN NEW.profile_id IS NULL
BEGIN UPDATE recurrence_occurrences SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE recurrence_id = NEW.recurrence_id AND occurrence_date = NEW.occurrence_date; END;
CREATE TRIGGER IF NOT EXISTS trg_goal_contributions_profile_default AFTER INSERT ON goal_contributions WHEN NEW.profile_id IS NULL
BEGIN UPDATE goal_contributions SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_import_batches_profile_default AFTER INSERT ON import_batches WHEN NEW.profile_id IS NULL
BEGIN UPDATE import_batches SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE request_id = NEW.request_id; END;
CREATE TRIGGER IF NOT EXISTS trg_import_entries_profile_default AFTER INSERT ON import_entries WHEN NEW.profile_id IS NULL
BEGIN UPDATE import_entries SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_financial_metadata_profile_default AFTER INSERT ON financial_metadata WHEN NEW.profile_id IS NULL
BEGIN UPDATE financial_metadata SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_credit_cards_profile_default AFTER INSERT ON credit_cards WHEN NEW.profile_id IS NULL
BEGIN UPDATE credit_cards SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_purchases_profile_default AFTER INSERT ON card_purchases WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_purchases SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_invoices_profile_default AFTER INSERT ON card_invoices WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_invoices SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_installments_profile_default AFTER INSERT ON card_installments WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_installments SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_invoice_events_profile_default AFTER INSERT ON invoice_events WHEN NEW.profile_id IS NULL
BEGIN UPDATE invoice_events SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_attachments_profile_default AFTER INSERT ON attachments WHEN NEW.profile_id IS NULL
BEGIN UPDATE attachments SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;
CREATE TRIGGER IF NOT EXISTS trg_card_import_entries_profile_default AFTER INSERT ON card_import_entries WHEN NEW.profile_id IS NULL
BEGIN UPDATE card_import_entries SET profile_id = COALESCE((SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1),1) WHERE id = NEW.id; END;

-- Unicidade case-insensitive por perfil (e global para perfis), sem remover dados legados.
CREATE TRIGGER trg_accounts_unique_name_insert BEFORE INSERT ON accounts
WHEN EXISTS (
    SELECT 1 FROM accounts
    WHERE COALESCE(profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
          = COALESCE(NEW.profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
      AND lower(trim(name)) = lower(trim(NEW.name))
)
BEGIN SELECT RAISE(ABORT, 'Já existe uma conta com esse nome.'); END;
CREATE TRIGGER trg_accounts_unique_name_update BEFORE UPDATE OF name, profile_id ON accounts
WHEN EXISTS (
    SELECT 1 FROM accounts
    WHERE id != OLD.id
      AND COALESCE(profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
          = COALESCE(NEW.profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
      AND lower(trim(name)) = lower(trim(NEW.name))
)
BEGIN SELECT RAISE(ABORT, 'Já existe uma conta com esse nome.'); END;

CREATE TRIGGER trg_categories_unique_name_insert BEFORE INSERT ON categories
WHEN EXISTS (
    SELECT 1 FROM categories
    WHERE COALESCE(profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
          = COALESCE(NEW.profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
      AND type = NEW.type
      AND COALESCE(parent_id, 0) = COALESCE(NEW.parent_id, 0)
      AND lower(trim(name)) = lower(trim(NEW.name))
)
BEGIN SELECT RAISE(ABORT, 'Já existe uma categoria com esse nome, tipo e categoria principal.'); END;
CREATE TRIGGER trg_categories_unique_name_update BEFORE UPDATE OF name, type, parent_id, profile_id ON categories
WHEN EXISTS (
    SELECT 1 FROM categories
    WHERE id != OLD.id
      AND COALESCE(profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
          = COALESCE(NEW.profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
      AND type = NEW.type
      AND COALESCE(parent_id, 0) = COALESCE(NEW.parent_id, 0)
      AND lower(trim(name)) = lower(trim(NEW.name))
)
BEGIN SELECT RAISE(ABORT, 'Já existe uma categoria com esse nome, tipo e categoria principal.'); END;

CREATE TRIGGER trg_credit_cards_unique_name_insert BEFORE INSERT ON credit_cards
WHEN EXISTS (
    SELECT 1 FROM credit_cards
    WHERE COALESCE(profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
          = COALESCE(NEW.profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
      AND lower(trim(name)) = lower(trim(NEW.name))
)
BEGIN SELECT RAISE(ABORT, 'Já existe um cartão com esse nome.'); END;
CREATE TRIGGER trg_credit_cards_unique_name_update BEFORE UPDATE OF name, profile_id ON credit_cards
WHEN EXISTS (
    SELECT 1 FROM credit_cards
    WHERE id != OLD.id
      AND COALESCE(profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
          = COALESCE(NEW.profile_id, (SELECT id FROM profiles WHERE active=1 ORDER BY id LIMIT 1), 1)
      AND lower(trim(name)) = lower(trim(NEW.name))
)
BEGIN SELECT RAISE(ABORT, 'Já existe um cartão com esse nome.'); END;

CREATE TRIGGER trg_profiles_unique_name_insert BEFORE INSERT ON profiles
WHEN EXISTS (SELECT 1 FROM profiles WHERE lower(trim(name)) = lower(trim(NEW.name)))
BEGIN SELECT RAISE(ABORT, 'Já existe um perfil com esse nome.'); END;
CREATE TRIGGER trg_profiles_unique_name_update BEFORE UPDATE OF name ON profiles
WHEN EXISTS (SELECT 1 FROM profiles WHERE id != OLD.id AND lower(trim(name)) = lower(trim(NEW.name)))
BEGIN SELECT RAISE(ABORT, 'Já existe um perfil com esse nome.'); END;

CREATE TRIGGER trg_erp_partners_unique_name_insert BEFORE INSERT ON erp_partners
WHEN EXISTS (SELECT 1 FROM erp_partners WHERE profile_id = NEW.profile_id AND lower(trim(name)) = lower(trim(NEW.name)))
BEGIN SELECT RAISE(ABORT, 'Já existe um cliente/fornecedor com esse nome.'); END;
CREATE TRIGGER trg_erp_partners_unique_name_update BEFORE UPDATE OF name, profile_id ON erp_partners
WHEN EXISTS (SELECT 1 FROM erp_partners WHERE id != OLD.id AND profile_id = NEW.profile_id AND lower(trim(name)) = lower(trim(NEW.name)))
BEGIN SELECT RAISE(ABORT, 'Já existe um cliente/fornecedor com esse nome.'); END;

CREATE TRIGGER trg_erp_products_unique_name_insert BEFORE INSERT ON erp_products
WHEN EXISTS (SELECT 1 FROM erp_products WHERE profile_id = NEW.profile_id AND lower(trim(name)) = lower(trim(NEW.name)))
BEGIN SELECT RAISE(ABORT, 'Já existe um produto com esse nome.'); END;
CREATE TRIGGER trg_erp_products_unique_name_update BEFORE UPDATE OF name, profile_id ON erp_products
WHEN EXISTS (SELECT 1 FROM erp_products WHERE id != OLD.id AND profile_id = NEW.profile_id AND lower(trim(name)) = lower(trim(NEW.name)))
BEGIN SELECT RAISE(ABORT, 'Já existe um produto com esse nome.'); END;

CREATE TRIGGER trg_erp_products_unique_sku_insert BEFORE INSERT ON erp_products
WHEN NEW.sku IS NOT NULL AND trim(NEW.sku) != ''
 AND EXISTS (
    SELECT 1 FROM erp_products
    WHERE profile_id = NEW.profile_id
      AND sku IS NOT NULL AND trim(sku) != ''
      AND lower(trim(sku)) = lower(trim(NEW.sku))
 )
BEGIN SELECT RAISE(ABORT, 'Já existe um produto com esse SKU.'); END;
CREATE TRIGGER trg_erp_products_unique_sku_update BEFORE UPDATE OF sku, profile_id ON erp_products
WHEN NEW.sku IS NOT NULL AND trim(NEW.sku) != ''
 AND EXISTS (
    SELECT 1 FROM erp_products
    WHERE id != OLD.id
      AND profile_id = NEW.profile_id
      AND sku IS NOT NULL AND trim(sku) != ''
      AND lower(trim(sku)) = lower(trim(NEW.sku))
 )
BEGIN SELECT RAISE(ABORT, 'Já existe um produto com esse SKU.'); END;

CREATE TRIGGER trg_erp_nfe_unique_access_key_insert BEFORE INSERT ON erp_nfe
WHEN NEW.access_key IS NOT NULL AND trim(NEW.access_key) != ''
 AND EXISTS (
    SELECT 1 FROM erp_nfe
    WHERE profile_id = NEW.profile_id
      AND access_key IS NOT NULL AND trim(access_key) != ''
      AND lower(trim(access_key)) = lower(trim(NEW.access_key))
 )
BEGIN SELECT RAISE(ABORT, 'Já existe uma NF-e com essa chave de acesso.'); END;
CREATE TRIGGER trg_erp_nfe_unique_access_key_update BEFORE UPDATE OF access_key, profile_id ON erp_nfe
WHEN NEW.access_key IS NOT NULL AND trim(NEW.access_key) != ''
 AND EXISTS (
    SELECT 1 FROM erp_nfe
    WHERE id != OLD.id
      AND profile_id = NEW.profile_id
      AND access_key IS NOT NULL AND trim(access_key) != ''
      AND lower(trim(access_key)) = lower(trim(NEW.access_key))
 )
BEGIN SELECT RAISE(ABORT, 'Já existe uma NF-e com essa chave de acesso.'); END;
