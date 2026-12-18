CREATE TABLE legacy_account_deletions (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    deleted_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
