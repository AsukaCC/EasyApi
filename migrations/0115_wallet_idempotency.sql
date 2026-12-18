CREATE TABLE legacy_wallet_idempotency (
    digest BLOB PRIMARY KEY CHECK(length(digest)=32),
    transaction_id TEXT NOT NULL UNIQUE REFERENCES legacy_wallet_history(id)
) STRICT, WITHOUT ROWID;
