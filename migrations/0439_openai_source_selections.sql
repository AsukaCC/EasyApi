CREATE TABLE legacy_openai_last_scheduled (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    selected_at INTEGER NOT NULL CHECK(selected_at>0),
    expires_ms INTEGER NOT NULL CHECK(expires_ms>0)
) STRICT, WITHOUT ROWID;

CREATE VIEW current_openai_last_scheduled AS
SELECT account_id, selected_at FROM openai_account_last_scheduled
WHERE selected_at>unixepoch()-5184000
UNION ALL
SELECT b.account_id, s.selected_at FROM account_import_origins b
JOIN legacy_account_creation_manifest m ON m.source_id=b.source_id
JOIN legacy_openai_last_scheduled s ON s.account_id=b.source_account_id
WHERE s.expires_ms>unixepoch('subsec')*1000;
