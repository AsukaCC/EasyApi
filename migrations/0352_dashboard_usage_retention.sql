CREATE TABLE dashboard_usage_retention (
    scope TEXT PRIMARY KEY,
    cutoff_us INTEGER NOT NULL,
    cursor_us INTEGER,
    receipt_id TEXT,
    CHECK ((cursor_us IS NULL) = (receipt_id IS NULL))
) STRICT, WITHOUT ROWID;
