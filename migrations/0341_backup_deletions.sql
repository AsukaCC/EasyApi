CREATE TABLE backup_deletions (
    record_id TEXT PRIMARY KEY REFERENCES backup_records(id) ON DELETE CASCADE,
    owner TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
