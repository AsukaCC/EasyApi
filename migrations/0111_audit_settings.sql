CREATE TABLE audit_settings (
    name TEXT PRIMARY KEY CHECK (name = 'audit_log_retention_days'),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
