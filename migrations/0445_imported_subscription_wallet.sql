-- The original hold and its allocations remain an immutable opening snapshot.
CREATE TABLE imported_subscription_wallet_events (
    id TEXT PRIMARY KEY NOT NULL,
    order_id TEXT NOT NULL UNIQUE REFERENCES legacy_order_inventory(id),
    hold_id TEXT NOT NULL UNIQUE REFERENCES legacy_wallet_holds(id),
    action TEXT NOT NULL CHECK(action IN ('capture','debit')),
    amount TEXT NOT NULL, recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL, created_at_us INTEGER NOT NULL
) STRICT;

DROP VIEW current_order_wallet_holds;
CREATE VIEW current_order_wallet_holds AS
SELECT h.id,h.user_id,h.purpose,h.reference_id,
   CASE WHEN c.action='capture' THEN 'captured' WHEN r.id IS NOT NULL THEN 'released' ELSE h.status END AS status,
   h.amount,h.recharge_amount,h.bonus_amount
FROM legacy_wallet_holds h LEFT JOIN order_wallet_releases r ON r.hold_id=h.id
LEFT JOIN imported_subscription_wallet_events c ON c.hold_id=h.id;

DROP VIEW subscription_wallet_events;
CREATE VIEW subscription_wallet_events AS
SELECT l.id,h.user_id,'hold' AS action,h.order_id AS source_id,'subscription balance offset' AS notes,
       h.created_at_us,l.amount,l.recharge_amount,l.bonus_amount,l.recharge_before,l.recharge_after,l.bonus_before,l.bonus_after
FROM subscription_hold_ledger l JOIN subscription_order_holds h ON h.id=l.hold_id
UNION ALL
SELECT s.id,h.user_id,s.action,h.order_id,CASE s.action WHEN 'capture' THEN 'capture wallet hold' ELSE 'release wallet hold' END,
       s.created_at_us,s.amount,s.recharge_amount,s.bonus_amount,s.recharge_before,s.recharge_after,s.bonus_before,s.bonus_after
FROM subscription_hold_settlements s JOIN subscription_order_holds h ON h.id=s.hold_id
UNION ALL
SELECT e.id,h.user_id,e.action,e.order_id,
       CASE e.action WHEN 'debit' THEN 'payment arrived after wallet hold was released' ELSE 'capture wallet hold' END,
       e.created_at_us,e.amount,e.recharge_amount,e.bonus_amount,e.recharge_before,e.recharge_after,e.bonus_before,e.bonus_after
FROM imported_subscription_wallet_events e JOIN legacy_wallet_holds h ON h.id=e.hold_id;

DROP VIEW subscription_hold_point_events;
CREATE VIEW subscription_hold_point_events AS
SELECT id,user_id,action,CASE action WHEN 'debit' THEN 'subscription_late_payment' ELSE 'subscription_order' END AS source_type,
       source_id,notes,created_at_us,1 AS snapshot_version,
       recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after FROM subscription_wallet_events;
