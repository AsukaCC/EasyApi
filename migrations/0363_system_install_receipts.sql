CREATE TABLE system_install_receipts (
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    status TEXT NOT NULL CHECK(status IN ('succeeded','processing','failed_retryable')),
    locked_us INTEGER,
    expires_us INTEGER NOT NULL,
    envelope BLOB,
    PRIMARY KEY(scope,key_hash),
    CHECK(envelope IS NULL OR status='succeeded')
) STRICT, WITHOUT ROWID;
CREATE INDEX system_install_receipt_expiry ON system_install_receipts(expires_us);
CREATE TABLE legacy_system_install_manifest (
    operation TEXT PRIMARY KEY CHECK(operation IN ('update','rollback')),
    source_id TEXT NOT NULL,
    receipts INTEGER NOT NULL CHECK(receipts>=0),
    unreadable_successes INTEGER NOT NULL CHECK(unreadable_successes BETWEEN 0 AND receipts)
) STRICT, WITHOUT ROWID;
