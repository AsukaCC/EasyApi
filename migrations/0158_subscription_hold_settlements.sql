CREATE TABLE subscription_hold_settlements (
    id TEXT NOT NULL PRIMARY KEY,
    hold_id TEXT NOT NULL UNIQUE REFERENCES subscription_order_holds(id) ON DELETE CASCADE,
    action TEXT NOT NULL CHECK(action IN ('capture','release')),
    amount TEXT NOT NULL, recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL, created_at_us INTEGER NOT NULL
) STRICT;

CREATE VIEW subscription_wallet_events AS
SELECT l.id,h.user_id,'hold' AS action,h.order_id AS source_id,'subscription balance offset' AS notes,
       h.created_at_us,l.amount,l.recharge_amount,l.bonus_amount,l.recharge_before,l.recharge_after,l.bonus_before,l.bonus_after
FROM subscription_hold_ledger l JOIN subscription_order_holds h ON h.id=l.hold_id
UNION ALL
SELECT s.id,h.user_id,s.action,h.order_id,CASE s.action WHEN 'capture' THEN 'capture wallet hold' ELSE 'release wallet hold' END,
       s.created_at_us,s.amount,s.recharge_amount,s.bonus_amount,s.recharge_before,s.recharge_after,s.bonus_before,s.bonus_after
FROM subscription_hold_settlements s JOIN subscription_order_holds h ON h.id=s.hold_id;
DROP VIEW subscription_hold_point_events;
CREATE VIEW subscription_hold_point_events AS
SELECT id,user_id,action,'subscription_order' AS source_type,source_id,notes,created_at_us,1 AS snapshot_version,
       recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after FROM subscription_wallet_events;

DROP VIEW admin_payment_plan_catalog;
CREATE VIEW admin_payment_plan_catalog AS
SELECT p.*,coalesce(s.stock_frozen,0)+(SELECT count(*) FROM subscription_order_holds h
    WHERE h.plan_id=p.id AND h.stock_reserved=1
    AND NOT EXISTS(SELECT 1 FROM subscription_hold_settlements t WHERE t.hold_id=h.id)) AS stock_frozen,
    g.platform AS group_platform,g.name AS group_name,g.rate_units,g.config
FROM managed_payment_plans p LEFT JOIN current_plan_stock s USING(id)
LEFT JOIN groups g ON g.id=p.group_id AND g.deleted_at IS NULL;
