CREATE TABLE account_session_samples (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id),
    observed_us INTEGER NOT NULL,
    start_us INTEGER,
    end_us INTEGER,
    status TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE VIEW current_account_session_windows AS
SELECT account_id,start_us,end_us,status FROM account_session_samples
UNION ALL
SELECT b.account_id,b.start_us,b.end_us,b.status FROM bound_account_session_windows b
WHERE NOT EXISTS (SELECT 1 FROM account_session_samples s WHERE s.account_id=b.account_id);
