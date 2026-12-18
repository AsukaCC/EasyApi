-- Idempotent admin subscription expiry adjustments. Imported receipts are read-only evidence.
CREATE TABLE admin_extend_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key_hash TEXT NOT NULL UNIQUE CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    expires_us INTEGER NOT NULL,
    response TEXT CHECK(response IS NULL OR json_valid(response))
) STRICT;
CREATE INDEX admin_extend_expiry ON admin_extend_requests(expires_us);
CREATE TABLE legacy_admin_extend_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0), replayable INTEGER NOT NULL CHECK(replayable BETWEEN 0 AND records)
) STRICT;
