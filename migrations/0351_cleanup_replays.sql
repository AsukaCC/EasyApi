CREATE TABLE legacy_cleanup_replays (
    scope TEXT NOT NULL, key_hash TEXT NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    status TEXT NOT NULL CHECK(status IN ('processing','failed_retryable','succeeded','adopted')),
    locked_us INTEGER, expires_us INTEGER NOT NULL, envelope BLOB,
    PRIMARY KEY(scope,key_hash)
) STRICT, WITHOUT ROWID;
ALTER TABLE legacy_usage_cleanup_manifest ADD COLUMN replay_records INTEGER CHECK(replay_records>=0);
