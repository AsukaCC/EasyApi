-- Expiring scheduler hints. Only a keyed digest of the session identity is stored.
CREATE TABLE gemini_session_accounts (
    session_tag BLOB PRIMARY KEY NOT NULL CHECK(length(session_tag)=32),
    account_id TEXT NOT NULL REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX gemini_session_expiry ON gemini_session_accounts(expires_at);
