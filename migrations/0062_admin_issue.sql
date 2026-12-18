-- The upstream confirmation namespace is independent of the weekly quota reset namespace.
CREATE TABLE admin_issue_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT, key_hash TEXT NOT NULL UNIQUE CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64), expires_us INTEGER NOT NULL,
    imported INTEGER NOT NULL DEFAULT 0 CHECK(imported IN (0,1)),
    receipt TEXT CHECK(receipt IS NULL OR (imported=1 AND json_valid(receipt)))
) STRICT;
CREATE INDEX admin_issue_expiry ON admin_issue_requests(expires_us);
CREATE TABLE admin_issue_items (
    request_id INTEGER NOT NULL REFERENCES admin_issue_requests(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL, result TEXT NOT NULL CHECK(json_valid(result)), PRIMARY KEY(request_id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE legacy_admin_issue_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0), replayable INTEGER NOT NULL CHECK(replayable BETWEEN 0 AND records)
) STRICT;
