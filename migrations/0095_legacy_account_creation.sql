CREATE TABLE legacy_account_creation_times (
    account_id TEXT PRIMARY KEY,
    created_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_account_creation_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    accounts INTEGER NOT NULL CHECK(accounts>=0)
) STRICT;

CREATE VIEW bound_account_creation_times AS
SELECT b.account_id, c.created_us
FROM account_import_origins b
JOIN legacy_account_creation_manifest m ON m.source_id=b.source_id
JOIN legacy_account_creation_times c ON c.account_id=b.source_account_id;
