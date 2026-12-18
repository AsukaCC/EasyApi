CREATE TABLE user_affiliate_ledger (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    action TEXT NOT NULL,
    amount TEXT NOT NULL,
    source_user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    source_order_id TEXT,
    source_order_kind TEXT GENERATED ALWAYS AS ('order') VIRTUAL,
    frozen_until_us INTEGER,
    balance_after TEXT,
    aff_quota_after TEXT,
    aff_frozen_quota_after TEXT,
    aff_history_quota_after TEXT,
    reserved_reversal_amount TEXT NOT NULL DEFAULT '0.00000000',
    reversed_amount TEXT NOT NULL DEFAULT '0.00000000',
    created_us INTEGER NOT NULL,
    updated_us INTEGER NOT NULL,
    FOREIGN KEY(source_order_kind,source_order_id) REFERENCES payment_history_records(kind,id)
) STRICT, WITHOUT ROWID;
CREATE INDEX affiliate_ledger_owner_time ON user_affiliate_ledger(user_id,created_us DESC,id DESC);
CREATE INDEX affiliate_ledger_source_order ON user_affiliate_ledger(source_order_id) WHERE source_order_id IS NOT NULL;
CREATE INDEX affiliate_ledger_frozen ON user_affiliate_ledger(user_id,frozen_until_us) WHERE frozen_until_us IS NOT NULL;
