CREATE TABLE antigravity_oauth_sessions (
    session_id TEXT PRIMARY KEY,
    envelope BLOB NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX antigravity_oauth_session_expiry ON antigravity_oauth_sessions(expires_at);
