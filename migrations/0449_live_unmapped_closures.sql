-- A paid source call can outlive its ingress group or control mapping. Keep
-- the terminal financial link independently of the short-lived sideband grant.
CREATE TABLE live_unmapped_closures (
    source_id TEXT NOT NULL,
    call_hash BLOB NOT NULL CHECK(length(call_hash)=32),
    usage_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    key_id TEXT NOT NULL,
    source_account_id TEXT NOT NULL,
    entry_group_id TEXT,
    closed_ms INTEGER NOT NULL,
    PRIMARY KEY(source_id,call_hash),
    UNIQUE(source_id,usage_id)
) STRICT, WITHOUT ROWID;
