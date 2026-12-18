CREATE TABLE affiliate_refund_wallet_events (
    id TEXT PRIMARY KEY, refund_id TEXT NOT NULL REFERENCES affiliate_refund_reservations(refund_id) ON DELETE CASCADE,
    action TEXT NOT NULL CHECK(action IN ('hold','release','capture')),
    amount TEXT NOT NULL,recharge_amount TEXT NOT NULL,bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL,recharge_after TEXT NOT NULL,bonus_before TEXT NOT NULL,bonus_after TEXT NOT NULL,
    created_at_us INTEGER NOT NULL, UNIQUE(refund_id,action)
) STRICT;
CREATE TABLE affiliate_refund_wallet_allocations (
    refund_id TEXT NOT NULL REFERENCES affiliate_refund_reservations(refund_id) ON DELETE CASCADE,
    grant_id TEXT NOT NULL REFERENCES wallet_bonus_grants(id),amount TEXT NOT NULL,
    PRIMARY KEY(refund_id,grant_id)
) STRICT;
CREATE VIEW affiliate_refund_wallet_history AS
SELECT e.id,r.inviter_id AS user_id,e.action,e.amount,e.refund_id AS source_id,
    CASE e.action WHEN 'hold' THEN 'reserve transferred affiliate rebate for payment refund'
    WHEN 'release' THEN 'release wallet hold' ELSE 'capture wallet hold' END AS notes,
    e.created_at_us,e.recharge_amount,e.bonus_amount,e.recharge_before,e.recharge_after,e.bonus_before,e.bonus_after
FROM affiliate_refund_wallet_events e JOIN affiliate_refund_reservations r USING(refund_id);
CREATE VIEW affiliate_refund_point_events AS
SELECT id,user_id,action,'affiliate_refund' AS source_type,source_id,notes,created_at_us,1 AS snapshot_version,
    recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after FROM affiliate_refund_wallet_history;
