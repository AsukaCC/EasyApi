CREATE TABLE account_import_origins (
    source_id TEXT NOT NULL,
    source_account_id TEXT NOT NULL,
    account_id TEXT NOT NULL UNIQUE REFERENCES upstream_accounts(id),
    payload_tag BLOB NOT NULL CHECK(length(payload_tag)=32),
    outcome TEXT NOT NULL CHECK(json_valid(outcome)),
    PRIMARY KEY(source_id,source_account_id)
) STRICT, WITHOUT ROWID;
