CREATE TABLE subscription_order_holds (
    id TEXT NOT NULL PRIMARY KEY,
    order_id TEXT NOT NULL UNIQUE, kind TEXT NOT NULL DEFAULT 'order' CHECK(kind='order'),
    user_id TEXT NOT NULL REFERENCES users(id), plan_id TEXT NOT NULL,
    trade_no TEXT NOT NULL UNIQUE, amount TEXT NOT NULL,
    stock_reserved INTEGER NOT NULL CHECK(stock_reserved IN (0,1)),
    created_at_us INTEGER NOT NULL,
    FOREIGN KEY(kind,order_id) REFERENCES payment_history_records(kind,id) ON DELETE CASCADE
) STRICT;
CREATE INDEX subscription_order_hold_plan ON subscription_order_holds(plan_id) WHERE stock_reserved=1;
CREATE TABLE subscription_hold_allocations (
    hold_id TEXT NOT NULL REFERENCES subscription_order_holds(id) ON DELETE CASCADE,
    grant_id TEXT NOT NULL REFERENCES wallet_bonus_grants(id),
    amount TEXT NOT NULL, PRIMARY KEY(hold_id,grant_id)
) STRICT;
CREATE TABLE subscription_hold_ledger (
    id TEXT NOT NULL PRIMARY KEY,
    hold_id TEXT NOT NULL UNIQUE REFERENCES subscription_order_holds(id) ON DELETE CASCADE,
    amount TEXT NOT NULL,recharge_amount TEXT NOT NULL,bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL,recharge_after TEXT NOT NULL,bonus_before TEXT NOT NULL,bonus_after TEXT NOT NULL
) STRICT;
CREATE VIEW subscription_hold_point_events AS
SELECT l.id,h.user_id,'hold' AS action,'subscription_order' AS source_type,h.order_id AS source_id,
       'subscription balance offset' AS notes,h.created_at_us,1 AS snapshot_version,
       l.recharge_amount,l.bonus_amount,l.recharge_before,l.recharge_after,l.bonus_before,l.bonus_after
FROM subscription_hold_ledger l JOIN subscription_order_holds h ON h.id=l.hold_id;
DROP VIEW admin_payment_plan_catalog;
CREATE VIEW admin_payment_plan_catalog AS
SELECT p.*,coalesce(s.stock_frozen,0)+(SELECT count(*) FROM subscription_order_holds h
    WHERE h.plan_id=p.id AND h.stock_reserved=1) AS stock_frozen,g.platform AS group_platform,
    g.name AS group_name,g.rate_units,g.config
FROM managed_payment_plans p LEFT JOIN current_plan_stock s USING(id)
LEFT JOIN groups g ON g.id=p.group_id AND g.deleted_at IS NULL;
