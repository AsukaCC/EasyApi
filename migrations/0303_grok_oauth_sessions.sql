CREATE TABLE grok_oauth_sessions (
    session_id TEXT PRIMARY KEY,
    owner_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- NULL marks a consumed code exchange. A canceled request cannot release it for replay.
    envelope BLOB,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX grok_oauth_session_expiry ON grok_oauth_sessions(expires_at);
