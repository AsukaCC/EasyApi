CREATE TABLE redeem_codes (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    type TEXT NOT NULL DEFAULT 'balance',
    value TEXT NOT NULL DEFAULT '0',
    status TEXT NOT NULL DEFAULT 'unused',
    used_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    used_us INTEGER,
    notes TEXT,
    created_us INTEGER NOT NULL,
    expires_us INTEGER,
    group_id TEXT REFERENCES groups(id) ON DELETE SET NULL,
    validity_days INTEGER NOT NULL DEFAULT 30,
    bonus_validity_days INTEGER NOT NULL DEFAULT 90
) STRICT;
