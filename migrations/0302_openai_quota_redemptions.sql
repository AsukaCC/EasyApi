-- Keep the provider's idempotency key across an ambiguous consume response or process restart.
CREATE TABLE openai_quota_redemptions (
    account_id TEXT NOT NULL REFERENCES upstream_account_data(account_id) ON DELETE CASCADE,
    workspace_tag BLOB NOT NULL CHECK(length(workspace_tag)=32),
    redeem_id TEXT NOT NULL,
    holder TEXT NOT NULL,
    lease_until INTEGER NOT NULL,
    PRIMARY KEY(account_id,workspace_tag)
) STRICT, WITHOUT ROWID;
