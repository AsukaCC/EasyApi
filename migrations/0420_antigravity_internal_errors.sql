-- The 24-hour window starts on the first failed round. Expired rows are
-- replaced on the next failure, so storage is bounded by the account count.
CREATE TABLE antigravity_internal_errors (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    rounds INTEGER NOT NULL CHECK(typeof(rounds)='integer' AND rounds>0),
    expires_ms INTEGER NOT NULL CHECK(expires_ms>0)
) WITHOUT ROWID;

-- Pending bindings use the original account UUID until the account backup is imported.
CREATE TABLE legacy_antigravity_internal_errors (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_kinds(account_id),
    rounds INTEGER NOT NULL CHECK(rounds>0),
    expires_ms INTEGER NOT NULL CHECK(expires_ms>0)
) STRICT, WITHOUT ROWID;
