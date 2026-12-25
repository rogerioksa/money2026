-- Estoque persistido em unidades de 1/10.000 e importações de NF-e idempotentes.
UPDATE erp_products SET stock_quantity = stock_quantity * 10000;
UPDATE erp_stock_movements SET quantity = quantity * 10000;

CREATE TABLE erp_nfe_stock_imports (
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    fingerprint TEXT NOT NULL CHECK(length(trim(fingerprint)) BETWEEN 1 AND 128),
    access_key TEXT,
    imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(profile_id, fingerprint)
) STRICT;

CREATE INDEX idx_erp_nfe_stock_imports_profile
    ON erp_nfe_stock_imports(profile_id, imported_at DESC);
