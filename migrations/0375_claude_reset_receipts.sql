CREATE TABLE claude_reset_receipts (
    key_hash TEXT PRIMARY KEY CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    status TEXT NOT NULL CHECK(status IN ('processing','succeeded','failed_retryable')),
    owner TEXT, locked_us INTEGER, expires_us INTEGER NOT NULL, envelope BLOB
) STRICT;
CREATE INDEX claude_reset_receipts_expiry ON claude_reset_receipts(expires_us);
CREATE TABLE claude_reset_org_fences (
    org_hash TEXT PRIMARY KEY CHECK(length(org_hash)=64),
    operation TEXT NOT NULL, outcome TEXT NOT NULL, reason TEXT NOT NULL,
    marked_us INTEGER NOT NULL, expires_us INTEGER NOT NULL
) STRICT;
CREATE INDEX claude_reset_fences_expiry ON claude_reset_org_fences(expires_us);
CREATE TABLE claude_reset_leases (
    scope TEXT PRIMARY KEY, owner TEXT NOT NULL, expires_us INTEGER NOT NULL
) STRICT;
CREATE INDEX claude_reset_leases_owner ON claude_reset_leases(owner);
CREATE TABLE legacy_claude_reset_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    receipts INTEGER NOT NULL, fences INTEGER NOT NULL
) STRICT;
