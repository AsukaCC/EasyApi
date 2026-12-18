-- Installing/upgrading a native wallet may use the fixed release's empty-settings
-- defaults. A legacy opening is not evidence of migrated grants or reward policy.
CREATE TABLE wallet_recharge_policy (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    tiers TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(tiers) AND json_type(tiers)='array'),
    affiliate_enabled INTEGER NOT NULL DEFAULT 0 CHECK(affiliate_enabled IN (0,1)),
    admin_rebate_enabled INTEGER NOT NULL DEFAULT 0 CHECK(admin_rebate_enabled IN (0,1))
) STRICT;
INSERT INTO wallet_recharge_policy(singleton) SELECT singleton FROM installation WHERE native_dispatch=1;
CREATE TRIGGER create_native_recharge_policy AFTER INSERT ON installation WHEN NEW.native_dispatch=1 BEGIN
    INSERT INTO wallet_recharge_policy(singleton) VALUES(1);
END;

CREATE TABLE admin_wallet_events (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id), actor_id TEXT NOT NULL,
    action TEXT NOT NULL CHECK(action IN ('credit','adjust','debit')),
    amount TEXT NOT NULL, recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL, bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL,
    source_id TEXT NOT NULL, notes TEXT NOT NULL, created_at_us INTEGER NOT NULL
) STRICT;
CREATE INDEX admin_wallet_by_user ON admin_wallet_events(user_id,created_at_us DESC,id DESC);
CREATE INDEX admin_wallet_by_time ON admin_wallet_events(created_at_us DESC,id DESC);
-- One used adjustment voucher per net change, not a second credit or usage row.
CREATE TABLE admin_balance_adjustments (
    id TEXT PRIMARY KEY NOT NULL, source_id TEXT NOT NULL UNIQUE, code TEXT NOT NULL UNIQUE,
    user_id TEXT NOT NULL REFERENCES users(id), value TEXT NOT NULL, notes TEXT NOT NULL, created_at_us INTEGER NOT NULL
) STRICT;
CREATE TABLE admin_wallet_receipts (
    key_digest BLOB PRIMARY KEY NOT NULL CHECK(length(key_digest)=32), fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
    response TEXT NOT NULL CHECK(json_valid(response)), expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX admin_wallet_receipts_expiry ON admin_wallet_receipts(expires_at);
