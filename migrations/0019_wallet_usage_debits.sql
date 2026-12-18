-- A balance opening is not a grant or a debit. Neither table is backfilled.
CREATE TABLE wallet_bonus_grants (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id),
    original_amount TEXT NOT NULL, remaining_amount TEXT NOT NULL,
    frozen_amount TEXT NOT NULL DEFAULT '0.00000000', spent_amount TEXT NOT NULL DEFAULT '0.00000000',
    expired_amount TEXT NOT NULL DEFAULT '0.00000000', reversed_amount TEXT NOT NULL DEFAULT '0.00000000',
    source_type TEXT NOT NULL, source_id TEXT NOT NULL DEFAULT '', status TEXT NOT NULL,
    created_at_us INTEGER NOT NULL, updated_at_us INTEGER NOT NULL, expires_at_us INTEGER
) STRICT;
CREATE UNIQUE INDEX wallet_grant_source ON wallet_bonus_grants(user_id,source_type,source_id) WHERE source_id<>'';
CREATE INDEX wallet_grant_fifo ON wallet_bonus_grants(user_id,created_at_us,id) WHERE remaining_amount<>'0.00000000';

-- Signed wallet entries. The gateway's complete usage record and its dedup marker
-- belong in the enclosing transaction; a wallet entry alone is not a usage log.
CREATE TABLE wallet_usage_debits (
    key_id TEXT NOT NULL REFERENCES personal_keys(id), request_tag BLOB NOT NULL CHECK(length(request_tag)=32),
    user_id TEXT NOT NULL REFERENCES users(id), fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
    amount TEXT NOT NULL, bonus_amount TEXT NOT NULL, recharge_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL, bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL,
    created_at_us INTEGER NOT NULL, PRIMARY KEY(key_id,request_tag)
) STRICT, WITHOUT ROWID;
CREATE INDEX wallet_usage_by_owner ON wallet_usage_debits(user_id,created_at_us);
