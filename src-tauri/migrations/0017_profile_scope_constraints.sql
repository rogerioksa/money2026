-- money26:fk_off_rebuild
-- 0017_profile_scope_constraints.sql: per-profile uniqueness for metadata/imports
PRAGMA foreign_keys=OFF;
DROP TRIGGER IF EXISTS transaction_metadata_insert;
DROP TRIGGER IF EXISTS transaction_metadata_update;
DROP TRIGGER IF EXISTS card_purchase_category_insert;
DROP TRIGGER IF EXISTS card_purchase_category_update;
DROP TRIGGER IF EXISTS metadata_kind_immutable;
CREATE TABLE financial_metadata_new (
 id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
 kind TEXT NOT NULL CHECK(kind IN ('method','merchant','intermediary')),
 name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 120),
 name_key TEXT NOT NULL CHECK(length(name_key) BETWEEN 1 AND 120),
 code TEXT CHECK(code IN ('cash','pix','debit','credit','boleto','transfer','automatic_debit','other')),
 active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1)),
 created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
 updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
 profile_id INTEGER REFERENCES profiles(id) ON DELETE CASCADE,
 CHECK((kind='method' AND code IS NOT NULL) OR (kind!='method' AND code IS NULL)),
 UNIQUE(profile_id, kind, name_key)
) STRICT;
INSERT INTO financial_metadata_new(id,kind,name,name_key,code,active,created_at,updated_at,profile_id)
 SELECT id,kind,name,name_key,code,active,created_at,updated_at,profile_id FROM financial_metadata;
DROP TABLE financial_metadata;
ALTER TABLE financial_metadata_new RENAME TO financial_metadata;
CREATE INDEX IF NOT EXISTS idx_financial_metadata_profile ON financial_metadata(profile_id, kind, name_key);
CREATE TRIGGER IF NOT EXISTS trg_financial_metadata_profile_default AFTER INSERT ON financial_metadata WHEN NEW.profile_id IS NULL
BEGIN UPDATE financial_metadata SET profile_id = COALESCE((SELECT active_profile_id FROM app_settings WHERE id=1),1) WHERE id = NEW.id; END;
CREATE TRIGGER transaction_metadata_insert BEFORE INSERT ON transactions BEGIN
 SELECT CASE WHEN (NEW.method_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.method_id AND kind='method')) OR (NEW.merchant_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.merchant_id AND kind='merchant')) OR (NEW.intermediary_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.intermediary_id AND kind='intermediary')) THEN RAISE(ABORT,'Referência de metadado incompatível') END;
END;
CREATE TRIGGER transaction_metadata_update BEFORE UPDATE OF method_id,merchant_id,intermediary_id ON transactions BEGIN
 SELECT CASE WHEN (NEW.method_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.method_id AND kind='method')) OR (NEW.merchant_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.merchant_id AND kind='merchant')) OR (NEW.intermediary_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.intermediary_id AND kind='intermediary')) THEN RAISE(ABORT,'Referência de metadado incompatível') END;
END;
CREATE TRIGGER metadata_kind_immutable BEFORE UPDATE OF kind ON financial_metadata WHEN NEW.kind!=OLD.kind BEGIN SELECT RAISE(ABORT,'Tipo de metadado imutável'); END;
CREATE TRIGGER card_purchase_category_insert BEFORE INSERT ON card_purchases BEGIN
 SELECT CASE WHEN NEW.category_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM categories WHERE id=NEW.category_id AND type='expense') THEN RAISE(ABORT,'Categoria de compra inválida') END;
 SELECT CASE WHEN NEW.merchant_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.merchant_id AND kind='merchant') THEN RAISE(ABORT,'Estabelecimento inválido') END;
 SELECT CASE WHEN NEW.intermediary_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.intermediary_id AND kind='intermediary') THEN RAISE(ABORT,'Intermediário inválido') END;
END;
CREATE TRIGGER card_purchase_category_update BEFORE UPDATE ON card_purchases BEGIN
 SELECT CASE WHEN NEW.category_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM categories WHERE id=NEW.category_id AND type='expense') THEN RAISE(ABORT,'Categoria de compra inválida') END;
 SELECT CASE WHEN NEW.merchant_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.merchant_id AND kind='merchant') THEN RAISE(ABORT,'Estabelecimento inválido') END;
 SELECT CASE WHEN NEW.intermediary_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM financial_metadata WHERE id=NEW.intermediary_id AND kind='intermediary') THEN RAISE(ABORT,'Intermediário inválido') END;
END;

-- Ensure every existing profile has default payment methods.
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','Dinheiro','dinheiro','cash',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='dinheiro');
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','PIX','pix','pix',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='pix');
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','Débito','débito','debit',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='débito');
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','Crédito','crédito','credit',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='crédito');
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','Boleto','boleto','boleto',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='boleto');
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','Transferência','transferência','transfer',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='transferência');
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','Débito automático','débito automático','automatic_debit',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='débito automático');
INSERT INTO financial_metadata(kind,name,name_key,code,profile_id)
SELECT 'method','Outro','outro','other',p.id FROM profiles p
WHERE NOT EXISTS (SELECT 1 FROM financial_metadata m WHERE m.profile_id=p.id AND m.kind='method' AND m.name_key='outro');
