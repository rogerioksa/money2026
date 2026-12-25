-- 0019_company_mei.sql: dados cadastrais do perfil Empresa e classificação de receitas para o
-- Relatório Mensal das Receitas Brutas (MEI).
-- Aditivo: colunas novas em `profiles` e `categories`, mais a tabela `transaction_mei`.
ALTER TABLE profiles ADD COLUMN document TEXT;
ALTER TABLE profiles ADD COLUMN legal_name TEXT;
ALTER TABLE profiles ADD COLUMN city TEXT;
ALTER TABLE categories ADD COLUMN mei_activity TEXT
    CHECK(mei_activity IS NULL OR mei_activity IN ('commerce','industry','services'));

CREATE TABLE transaction_mei (
    transaction_id INTEGER PRIMARY KEY REFERENCES transactions(id) ON DELETE CASCADE,
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    activity TEXT CHECK(activity IS NULL OR activity IN ('commerce','industry','services')),
    doc_issued INTEGER NOT NULL DEFAULT 0 CHECK(doc_issued IN (0,1)),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

CREATE INDEX idx_transaction_mei_profile ON transaction_mei(profile_id);
CREATE INDEX idx_categories_mei_activity ON categories(profile_id, mei_activity);
