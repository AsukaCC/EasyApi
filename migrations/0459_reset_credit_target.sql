-- Replays use the same encrypted credit selection as the original redemption.
ALTER TABLE openai_quota_redemptions ADD COLUMN target_envelope BLOB;
CREATE TABLE codex_auto_reset_backoff (
    account_id TEXT PRIMARY KEY REFERENCES upstream_account_data(account_id) ON DELETE CASCADE,
    retry_after INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
