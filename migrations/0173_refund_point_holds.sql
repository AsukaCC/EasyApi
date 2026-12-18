CREATE TABLE refund_point_holds (
    id TEXT PRIMARY KEY, refund_id TEXT NOT NULL UNIQUE, order_id TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'order' CHECK(kind='order'),
    user_id TEXT NOT NULL REFERENCES users(id), fingerprint TEXT NOT NULL,
    source_grant_id TEXT, allocated_bonus TEXT NOT NULL, expired_offset TEXT NOT NULL,
    amount TEXT NOT NULL, recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL, created_at_us INTEGER NOT NULL,
    FOREIGN KEY(kind,order_id) REFERENCES payment_history_records(kind,id) ON DELETE CASCADE
) STRICT;
CREATE INDEX refund_hold_owner ON refund_point_holds(user_id,created_at_us);
CREATE VIEW refund_hold_point_events AS
SELECT id,user_id,'hold' AS action,'payment_refund' AS source_type,refund_id AS source_id,
       'reserve points for payment refund' AS notes,created_at_us,1 AS snapshot_version,
       recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after
FROM refund_point_holds;
