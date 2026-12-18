CREATE TABLE affiliate_wallet_credits (
    id TEXT PRIMARY KEY,
    digest BLOB NOT NULL UNIQUE CHECK(length(digest)=32),
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_type TEXT NOT NULL,
    source_id TEXT NOT NULL,
    amount TEXT NOT NULL,
    recharge_balance TEXT NOT NULL,
    bonus_before TEXT NOT NULL,
    bonus_after TEXT NOT NULL,
    created_at_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX affiliate_credit_owner ON affiliate_wallet_credits(user_id,created_at_us DESC,id DESC);
