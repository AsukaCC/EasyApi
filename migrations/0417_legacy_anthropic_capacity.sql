-- Candidate rows use source account UUIDs. The normal import transaction binds them once.
CREATE TABLE legacy_anthropic_rpm (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_kinds(account_id),
    minute INTEGER NOT NULL CHECK(minute>=0),
    requests INTEGER NOT NULL CHECK(requests>0)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_anthropic_session_buckets (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_kinds(account_id),
    expires_ms INTEGER NOT NULL CHECK(expires_ms>0)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_anthropic_sessions (
    account_id TEXT NOT NULL REFERENCES legacy_anthropic_session_buckets(account_id) ON DELETE CASCADE,
    session_tag BLOB NOT NULL CHECK(length(session_tag)=32),
    last_seen INTEGER NOT NULL CHECK(last_seen>=0),
    PRIMARY KEY(account_id,session_tag)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_anthropic_bindings (
    group_key TEXT NOT NULL,
    session_tag BLOB NOT NULL CHECK(length(session_tag)=32),
    account_id TEXT NOT NULL REFERENCES legacy_account_kinds(account_id),
    expires_ms INTEGER NOT NULL CHECK(expires_ms>0),
    PRIMARY KEY(group_key,session_tag)
) STRICT, WITHOUT ROWID;
CREATE INDEX legacy_anthropic_binding_account ON legacy_anthropic_bindings(account_id);
ALTER TABLE anthropic_session_bindings ADD COLUMN imported_expires_ms INTEGER;
ALTER TABLE anthropic_session_buckets ADD COLUMN imported_expires_ms INTEGER;
DROP VIEW active_anthropic_session_activity;
CREATE VIEW active_anthropic_session_activity AS
SELECT s.account_id,s.session_tag,s.last_seen FROM anthropic_account_sessions s
JOIN anthropic_session_buckets b ON b.account_id=s.account_id
WHERE b.expires_at>unixepoch()
  AND (b.imported_expires_ms IS NULL OR b.imported_expires_ms>CAST(round(unixepoch('subsec')*1000) AS INTEGER));
