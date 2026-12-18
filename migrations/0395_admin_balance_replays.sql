CREATE TABLE legacy_admin_balance_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0)
) STRICT;

CREATE TABLE legacy_admin_balance_receipts (
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    status TEXT NOT NULL CHECK(status IN ('succeeded','processing','failed_retryable','adopted')),
    locked_us INTEGER,
    expires_us INTEGER NOT NULL,
    envelope BLOB,
    PRIMARY KEY(scope,key_hash)
) STRICT, WITHOUT ROWID;
