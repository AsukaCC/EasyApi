CREATE TABLE imported_refund_settlements (
    id TEXT PRIMARY KEY, hold_id TEXT NOT NULL UNIQUE REFERENCES legacy_wallet_holds(id) ON DELETE CASCADE,
    action TEXT NOT NULL CHECK(action IN ('capture','release')),
    amount TEXT NOT NULL,recharge_amount TEXT NOT NULL,bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL,recharge_after TEXT NOT NULL,bonus_before TEXT NOT NULL,bonus_after TEXT NOT NULL,
    created_at_us INTEGER NOT NULL
) STRICT;
DROP VIEW refund_hold_point_events;
DROP VIEW refund_wallet_events;
CREATE VIEW refund_wallet_events AS
SELECT id,user_id,'hold' AS action,refund_id AS source_id,'reserve points for payment refund' AS notes,
       created_at_us,amount,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after
FROM refund_point_holds
UNION ALL
SELECT s.id,h.user_id,s.action,h.refund_id,CASE s.action WHEN 'capture' THEN 'capture wallet hold' ELSE 'release wallet hold' END,
       s.created_at_us,s.amount,s.recharge_amount,s.bonus_amount,s.recharge_before,s.recharge_after,s.bonus_before,s.bonus_after
FROM refund_point_settlements s JOIN refund_point_holds h ON h.id=s.hold_id
UNION ALL
SELECT s.id,h.user_id,s.action,h.reference_id,CASE s.action WHEN 'capture' THEN 'capture wallet hold' ELSE 'release wallet hold' END,
       s.created_at_us,s.amount,s.recharge_amount,s.bonus_amount,s.recharge_before,s.recharge_after,s.bonus_before,s.bonus_after
FROM imported_refund_settlements s JOIN legacy_wallet_holds h ON h.id=s.hold_id;
CREATE VIEW refund_hold_point_events AS
SELECT id,user_id,action,'payment_refund' AS source_type,source_id,notes,created_at_us,1 AS snapshot_version,
       recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after FROM refund_wallet_events;
