CREATE TABLE account_stream_timeouts (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    count INTEGER NOT NULL CHECK (count>0),
    expires_at INTEGER NOT NULL
);
