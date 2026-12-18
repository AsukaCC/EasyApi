-- Local item checkpoints share a transaction with the corresponding quota update.
CREATE TABLE admin_weekly_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT, key_hash TEXT NOT NULL UNIQUE CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64), expires_us INTEGER NOT NULL,
    imported INTEGER NOT NULL DEFAULT 0 CHECK(imported IN (0,1)),
    receipt TEXT CHECK(receipt IS NULL OR (imported=1 AND json_valid(receipt)))
) STRICT;
CREATE INDEX admin_weekly_expiry ON admin_weekly_requests(expires_us);
CREATE TABLE admin_weekly_items (
    request_id INTEGER NOT NULL REFERENCES admin_weekly_requests(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL, result TEXT NOT NULL CHECK(json_valid(result)),
    PRIMARY KEY(request_id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE legacy_admin_weekly_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0), replayable INTEGER NOT NULL CHECK(replayable BETWEEN 0 AND records)
) STRICT;
