CREATE TABLE legacy_account_import_receipts (
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    status TEXT NOT NULL CHECK(status IN ('succeeded','processing','failed_retryable')),
    locked_us INTEGER,
    expires_us INTEGER NOT NULL,
    outcome TEXT CHECK(outcome IS NULL OR (status='succeeded' AND json_valid(outcome))),
    PRIMARY KEY(scope,key_hash)
) STRICT, WITHOUT ROWID;
