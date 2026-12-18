CREATE TABLE openai_search_sessions (
    group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    session_tag BLOB NOT NULL CHECK(length(session_tag)=32),
    account_id TEXT NOT NULL REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    priority_until INTEGER NOT NULL,
    expires_at INTEGER NOT NULL CHECK(expires_at>=priority_until),
    PRIMARY KEY(group_id, session_tag)
) STRICT, WITHOUT ROWID;
CREATE INDEX openai_search_session_expiry ON openai_search_sessions(expires_at);
