-- Historical usage survives operator status changes and deletion of a voucher.
CREATE TABLE consumed_redeem_ids (id TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO consumed_redeem_ids
SELECT id FROM redeem_codes WHERE status='used' OR used_by IS NOT NULL OR used_us IS NOT NULL;
CREATE TRIGGER redeem_insert_consumed AFTER INSERT ON redeem_codes
WHEN NEW.status='used' OR NEW.used_by IS NOT NULL OR NEW.used_us IS NOT NULL
BEGIN
    INSERT INTO consumed_redeem_ids VALUES(NEW.id) ON CONFLICT DO NOTHING;
END;
CREATE TRIGGER redeem_update_consumed AFTER UPDATE OF status,used_by,used_us ON redeem_codes
WHEN NEW.status='used' OR NEW.used_by IS NOT NULL OR NEW.used_us IS NOT NULL
BEGIN
    INSERT INTO consumed_redeem_ids VALUES(NEW.id) ON CONFLICT DO NOTHING;
END;

CREATE TABLE redeem_failures (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    attempts INTEGER NOT NULL, expires_us INTEGER NOT NULL
) STRICT;

CREATE TABLE redeem_wallet_events (
    id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL UNIQUE, action TEXT NOT NULL CHECK(action IN ('credit','debit')),
    amount TEXT NOT NULL, notes TEXT NOT NULL, created_at_us INTEGER NOT NULL,
    recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL
) STRICT;
CREATE INDEX redeem_wallet_by_user ON redeem_wallet_events(user_id,created_at_us DESC,id DESC);
CREATE VIEW redeem_wallet_point_events AS
SELECT id,user_id,action,'redeem_code' AS source_type,source_id,notes,created_at_us,
       1 AS snapshot_version,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after
FROM redeem_wallet_events;
CREATE INDEX legacy_wallet_by_source ON legacy_wallet_history(source_id);
CREATE INDEX wallet_grant_redeem_source ON wallet_bonus_grants(source_id) WHERE source_type='redeem_code';
