-- A successful creation receipt reserves its account while the provider call is in flight.
CREATE TABLE account_create_privacy (
    key_tag BLOB PRIMARY KEY REFERENCES proxy_create_receipts(key_tag) ON DELETE CASCADE,
    account_id TEXT NOT NULL,
    target_tag BLOB NOT NULL CHECK(length(target_tag)=32),
    claim TEXT NOT NULL,
    lease_until INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
