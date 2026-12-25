-- 0018_erp.sql: módulos ERP do perfil Empresa (base ERP Aberto, local-first).
-- Todos os dados são escopados por profile_id e acessíveis somente no perfil kind='business'.

CREATE TABLE erp_partners (
    id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 120),
    kind TEXT NOT NULL DEFAULT 'customer' CHECK(kind IN ('customer','supplier','both')),
    document TEXT,
    email TEXT,
    phone TEXT,
    notes TEXT,
    active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    UNIQUE(profile_id, name)
) STRICT;

CREATE TABLE erp_products (
    id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 120),
    sku TEXT,
    unit TEXT NOT NULL DEFAULT 'un' CHECK(length(trim(unit)) BETWEEN 1 AND 12),
    sale_price INTEGER NOT NULL DEFAULT 0 CHECK(sale_price >= 0),
    cost_price INTEGER NOT NULL DEFAULT 0 CHECK(cost_price >= 0),
    stock_quantity INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    UNIQUE(profile_id, name)
) STRICT;

CREATE TABLE erp_stock_movements (
    id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    product_id INTEGER NOT NULL REFERENCES erp_products(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('in','out','adjustment')),
    quantity INTEGER NOT NULL CHECK(quantity >= 0),
    date TEXT NOT NULL CHECK(length(date) = 10),
    description TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

CREATE TABLE erp_sales (
    id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    partner_id INTEGER REFERENCES erp_partners(id) ON DELETE SET NULL,
    product_id INTEGER REFERENCES erp_products(id) ON DELETE SET NULL,
    description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 200),
    quantity INTEGER NOT NULL DEFAULT 1 CHECK(quantity > 0),
    unit_price INTEGER NOT NULL DEFAULT 0 CHECK(unit_price >= 0),
    total INTEGER NOT NULL DEFAULT 0 CHECK(total >= 0),
    date TEXT NOT NULL CHECK(length(date) = 10),
    status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','paid','cancelled')),
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

CREATE TABLE erp_purchases (
    id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    partner_id INTEGER REFERENCES erp_partners(id) ON DELETE SET NULL,
    product_id INTEGER REFERENCES erp_products(id) ON DELETE SET NULL,
    description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 200),
    quantity INTEGER NOT NULL DEFAULT 1 CHECK(quantity > 0),
    unit_price INTEGER NOT NULL DEFAULT 0 CHECK(unit_price >= 0),
    total INTEGER NOT NULL DEFAULT 0 CHECK(total >= 0),
    date TEXT NOT NULL CHECK(length(date) = 10),
    status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','paid','cancelled')),
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

CREATE TABLE erp_nfe (
    id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    sale_id INTEGER REFERENCES erp_sales(id) ON DELETE SET NULL,
    number TEXT NOT NULL DEFAULT '',
    series TEXT NOT NULL DEFAULT '',
    access_key TEXT,
    status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','issued','cancelled')),
    amount INTEGER NOT NULL DEFAULT 0 CHECK(amount >= 0),
    issued_at TEXT,
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

CREATE TABLE erp_billings (
    id INTEGER PRIMARY KEY CHECK(id BETWEEN 1 AND 9007199254740991),
    profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    partner_id INTEGER REFERENCES erp_partners(id) ON DELETE SET NULL,
    sale_id INTEGER REFERENCES erp_sales(id) ON DELETE SET NULL,
    description TEXT NOT NULL CHECK(length(trim(description)) BETWEEN 1 AND 200),
    amount INTEGER NOT NULL CHECK(amount >= 0),
    due_date TEXT NOT NULL CHECK(length(due_date) = 10),
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','paid','cancelled')),
    paid_at TEXT,
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

CREATE INDEX idx_erp_partners_profile ON erp_partners(profile_id);
CREATE INDEX idx_erp_products_profile ON erp_products(profile_id);
CREATE INDEX idx_erp_stock_movements_profile ON erp_stock_movements(profile_id, date DESC, id DESC);
CREATE INDEX idx_erp_sales_profile ON erp_sales(profile_id, date DESC, id DESC);
CREATE INDEX idx_erp_purchases_profile ON erp_purchases(profile_id, date DESC, id DESC);
CREATE INDEX idx_erp_nfe_profile ON erp_nfe(profile_id, id DESC);
CREATE INDEX idx_erp_billings_profile ON erp_billings(profile_id, due_date, id);
