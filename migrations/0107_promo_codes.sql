CREATE TABLE promo_codes (
    id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, bonus_amount TEXT NOT NULL,
    bonus_validity_days INTEGER NOT NULL, max_uses INTEGER NOT NULL, used_count INTEGER NOT NULL,
    status TEXT NOT NULL, expires_us INTEGER, notes TEXT, created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX promo_codes_by_code ON promo_codes(code COLLATE NOCASE);
CREATE INDEX promo_codes_unicode ON promo_codes(code) WHERE length(code)<>length(CAST(code AS BLOB));
CREATE TABLE promo_code_usages (
    id TEXT PRIMARY KEY, promo_code_id TEXT NOT NULL REFERENCES promo_codes(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, bonus_amount TEXT NOT NULL, used_us INTEGER NOT NULL,
    UNIQUE(promo_code_id,user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX promo_code_usages_by_user ON promo_code_usages(user_id);
