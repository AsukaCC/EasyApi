CREATE TABLE gemini_oauth_sessions (
    session_id TEXT PRIMARY KEY,
    envelope BLOB NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX gemini_oauth_session_expiry ON gemini_oauth_sessions(expires_at);
