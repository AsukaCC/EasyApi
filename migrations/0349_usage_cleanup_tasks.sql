CREATE TABLE usage_cleanup_tasks (
    id TEXT NOT NULL PRIMARY KEY,
    source_id TEXT,
    status TEXT NOT NULL CHECK(status IN ('pending','running','succeeded','failed','canceled')),
    filters TEXT NOT NULL CHECK(json_valid(filters)),
    created_by TEXT NOT NULL,
    deleted_rows INTEGER NOT NULL DEFAULT 0 CHECK(deleted_rows >= 0),
    error_envelope BLOB,
    canceled_by TEXT, canceled_us INTEGER,
    started_us INTEGER, finished_us INTEGER,
    created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL
) STRICT;
CREATE INDEX usage_cleanup_history ON usage_cleanup_tasks(created_us DESC,id DESC);
CREATE INDEX usage_cleanup_pending ON usage_cleanup_tasks(status,created_us,id);
-- A prior SQLite candidate has no evidence of the source cleanup catalog, even when it is empty.
CREATE TABLE legacy_usage_cleanup_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL, imported_tasks INTEGER NOT NULL CHECK(imported_tasks>=0)
) STRICT;
