-- The ordinary account export includes only the currently assigned proxy.
CREATE TABLE legacy_account_fallback_origins (
    source_account_id TEXT PRIMARY KEY REFERENCES legacy_account_kinds(account_id),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT, WITHOUT ROWID;
