CREATE TABLE backup_creation (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    record_id TEXT NOT NULL REFERENCES backup_records(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) STRICT;
