-- Copied from the read-only source snapshot. Account files cannot add operation claims.
CREATE TABLE legacy_account_duplicates (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    operation_id TEXT NOT NULL CHECK(length(operation_id)=64 AND operation_id NOT GLOB '*[^0-9a-f]*')
) STRICT, WITHOUT ROWID;
CREATE INDEX legacy_account_duplicates_operation ON legacy_account_duplicates(operation_id);

-- An empty new inventory is distinguishable from an older candidate.
CREATE TABLE legacy_account_duplicate_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL UNIQUE,
    copies INTEGER NOT NULL CHECK(copies>=0)
) STRICT, WITHOUT ROWID;
