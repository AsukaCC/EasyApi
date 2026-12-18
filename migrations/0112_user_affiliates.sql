CREATE TABLE user_affiliates (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    aff_code TEXT NOT NULL UNIQUE,
    inviter_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    aff_count INTEGER NOT NULL DEFAULT 0,
    aff_quota TEXT NOT NULL DEFAULT '0.00000000',
    aff_frozen_quota TEXT NOT NULL DEFAULT '0.00000000',
    aff_history_quota TEXT NOT NULL DEFAULT '0.00000000',
    aff_rebate_rate_percent TEXT,
    aff_code_custom INTEGER NOT NULL DEFAULT 0 CHECK (aff_code_custom IN (0, 1)),
    regeneration_period_us INTEGER,
    aff_code_regeneration_count INTEGER NOT NULL DEFAULT 0,
    inviter_bound_us INTEGER,
    binding_reward_version INTEGER NOT NULL DEFAULT 0,
    created_us INTEGER NOT NULL,
    updated_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX user_affiliates_by_inviter ON user_affiliates(inviter_id);
