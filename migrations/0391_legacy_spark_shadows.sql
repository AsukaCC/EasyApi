CREATE TABLE legacy_spark_shadow_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    active_shadows INTEGER NOT NULL CHECK(active_shadows>=0)
) STRICT;

CREATE TABLE legacy_spark_shadows (
    source_account_id TEXT PRIMARY KEY REFERENCES legacy_account_kinds(account_id),
    source_parent_id TEXT NOT NULL REFERENCES legacy_account_kinds(account_id),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    UNIQUE(source_parent_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX legacy_account_kinds_linked_parent
    ON legacy_account_kinds(parent_account_id)
    WHERE parent_account_id IS NOT NULL;
