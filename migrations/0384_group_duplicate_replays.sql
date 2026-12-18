-- Original admin-group duplicate confirmations, kept separately from native retries.
CREATE TABLE legacy_group_duplicate_receipts (
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    status TEXT NOT NULL CHECK(status IN ('succeeded','processing','failed_retryable')),
    locked_us INTEGER,
    expires_us INTEGER NOT NULL,
    envelope BLOB,
    CHECK(envelope IS NULL OR status='succeeded'),
    PRIMARY KEY(scope,key_hash)
) STRICT, WITHOUT ROWID;
