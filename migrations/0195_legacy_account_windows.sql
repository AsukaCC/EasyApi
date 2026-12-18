CREATE TABLE legacy_account_session_windows (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    start_us INTEGER,
    end_us INTEGER,
    status TEXT
) STRICT, WITHOUT ROWID;

CREATE VIEW bound_account_session_windows AS
SELECT b.account_id,w.start_us,w.end_us,w.status
FROM account_import_origins b
JOIN legacy_account_creation_manifest m ON m.source_id=b.source_id
JOIN legacy_account_session_windows w ON w.account_id=b.source_account_id;
