CREATE TABLE account_refresh_attempts (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    attempt_id TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
