CREATE TABLE legacy_account_group_memberships (
    account_id TEXT NOT NULL REFERENCES legacy_account_creation_times(account_id),
    group_id TEXT NOT NULL,
    priority INTEGER NOT NULL,
    created_us INTEGER NOT NULL,
    source_group_deleted INTEGER NOT NULL DEFAULT 0 CHECK(source_group_deleted IN (0,1)),
    PRIMARY KEY(account_id,group_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_account_group_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    memberships INTEGER NOT NULL CHECK(memberships>=0)
) STRICT;
