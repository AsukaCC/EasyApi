-- Preserve the pinned upstream's distinction between missing, empty and stored JSON.
CREATE TABLE opencode_go_usage_settings (
    name TEXT PRIMARY KEY CHECK(name = 'opencode_go_usage_settings'),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
