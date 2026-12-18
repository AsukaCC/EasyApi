-- Only a new source snapshot can certify the bucket split and balances of
-- an imported transaction. A schema upgrade must leave the manifest empty.
CREATE TABLE legacy_point_details (
    id TEXT PRIMARY KEY NOT NULL REFERENCES legacy_wallet_history(id),
    source_type TEXT NOT NULL, snapshot_version INTEGER NOT NULL,
    recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL
) STRICT;
CREATE TABLE legacy_point_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0), point_rows INTEGER NOT NULL CHECK(point_rows>=0),
    recharge_sum TEXT NOT NULL, bonus_sum TEXT NOT NULL
) STRICT;
CREATE INDEX legacy_wallet_history_time ON legacy_wallet_history(created_at_us DESC,id DESC);
CREATE INDEX wallet_usage_time ON wallet_usage_debits(created_at_us DESC,public_id DESC);
