-- New candidates capture the account identity fields omitted from per-account ZIP manifests.
CREATE TABLE legacy_account_kinds (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    platform TEXT NOT NULL,
    account_type TEXT NOT NULL,
    parent_account_id TEXT
) STRICT, WITHOUT ROWID;
