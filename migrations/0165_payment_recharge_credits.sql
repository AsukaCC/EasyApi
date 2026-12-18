CREATE TABLE payment_recharge_credits (
    id TEXT PRIMARY KEY NOT NULL,
    order_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('recharge','bonus')),
    user_id TEXT NOT NULL REFERENCES users(id),
    amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL,
    recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL,
    bonus_after TEXT NOT NULL,
    created_at_us INTEGER NOT NULL,
    UNIQUE(order_id,kind)
) STRICT;
CREATE INDEX payment_recharge_credits_owner ON payment_recharge_credits(user_id,created_at_us,id);

CREATE VIEW payment_recharge_point_events AS
SELECT id,user_id,'credit' AS action,'payment_order' AS source_type,order_id AS source_id,
    CASE kind WHEN 'bonus' THEN 'balance recharge bonus points' ELSE 'balance recharge base points' END AS notes,
    created_at_us,1 AS snapshot_version,
    CASE kind WHEN 'recharge' THEN amount ELSE '0.00000000' END AS recharge_amount,
    CASE kind WHEN 'bonus' THEN amount ELSE '0.00000000' END AS bonus_amount,
    recharge_before,recharge_after,bonus_before,bonus_after FROM payment_recharge_credits;
