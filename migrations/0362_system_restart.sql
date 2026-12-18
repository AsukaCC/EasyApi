CREATE TABLE system_operation_state (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    restart_generation INTEGER NOT NULL DEFAULT 0 CHECK(restart_generation>=0),
    lock_owner TEXT,
    locked_us INTEGER,
    CHECK ((lock_owner IS NULL) = (locked_us IS NULL))
) STRICT;
INSERT INTO system_operation_state(singleton) VALUES(1);

CREATE TABLE system_restart_receipts (
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    status TEXT NOT NULL CHECK(status IN ('succeeded','processing','failed_retryable')),
    operation_id TEXT,
    locked_us INTEGER,
    expires_us INTEGER NOT NULL,
    PRIMARY KEY(scope,key_hash)
) STRICT, WITHOUT ROWID;
CREATE INDEX system_restart_receipt_expiry ON system_restart_receipts(expires_us);
CREATE TABLE legacy_restart_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    receipts INTEGER NOT NULL CHECK(receipts>=0)
) STRICT;
