CREATE TABLE legacy_account_reasons (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT, WITHOUT ROWID;
