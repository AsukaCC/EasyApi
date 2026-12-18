-- Absent rows on previously built candidates mean no PostgreSQL comparison is available.
CREATE TABLE legacy_account_export_settings (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_kinds(account_id),
    concurrency INTEGER NOT NULL,
    priority INTEGER NOT NULL,
    rate_multiplier TEXT NOT NULL,
    expires_at INTEGER,
    auto_pause INTEGER NOT NULL CHECK(auto_pause IN (0,1))
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_account_export_manifest (
    singleton INTEGER PRIMARY KEY REFERENCES legacy_account_creation_manifest(singleton) CHECK(singleton=1),
    accounts INTEGER NOT NULL CHECK(accounts>=0)
) STRICT;
