CREATE TABLE openai_account_last_scheduled (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    selected_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
