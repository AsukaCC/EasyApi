-- Account RPM uses a wall-clock minute. Keep at most one counter per account.
CREATE TABLE anthropic_account_rpm (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    minute INTEGER NOT NULL,
    requests INTEGER NOT NULL CHECK(typeof(requests)='integer' AND requests > 0)
) WITHOUT ROWID;

-- Store a keyed digest of the session identifier, never the client's metadata or prompt.
CREATE TABLE anthropic_session_bindings (
    group_key TEXT NOT NULL,
    session_tag BLOB NOT NULL CHECK(length(session_tag)=32),
    account_id TEXT NOT NULL REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL,
    PRIMARY KEY(group_key, session_tag)
) WITHOUT ROWID;
CREATE INDEX anthropic_session_expiry ON anthropic_session_bindings(expires_at);
