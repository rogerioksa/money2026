-- Auth local (senha unica) + perfis de trabalho.
CREATE TABLE profiles (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    kind TEXT NOT NULL CHECK (kind IN ('personal', 'business')),
    active INTEGER NOT NULL DEFAULT 0 CHECK (active IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE UNIQUE INDEX idx_profiles_single_active ON profiles(active) WHERE active = 1;
INSERT INTO profiles (id, name, kind, active) VALUES (1, 'Pessoal', 'personal', 1);

CREATE TABLE auth_credentials (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    password_hash TEXT NOT NULL CHECK (length(password_hash) > 0),
    salt TEXT NOT NULL CHECK (length(salt) > 0),
    iterations INTEGER NOT NULL CHECK (iterations > 0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

ALTER TABLE app_settings ADD COLUMN active_profile_id INTEGER REFERENCES profiles(id) ON DELETE SET NULL;
UPDATE app_settings SET active_profile_id = 1 WHERE id = 1;
