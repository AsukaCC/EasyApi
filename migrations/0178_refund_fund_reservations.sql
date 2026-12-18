CREATE TABLE refund_fund_reservations (
    refund_id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'order' CHECK(kind='order'),
    user_id TEXT NOT NULL REFERENCES users(id),
    fingerprint TEXT NOT NULL,
    source_grant_id TEXT,
    base_points TEXT NOT NULL, bonus_points TEXT NOT NULL,
    expired_offset TEXT NOT NULL, affiliate_points TEXT NOT NULL,
    wallet_hold_id TEXT UNIQUE REFERENCES refund_point_holds(id),
    affiliate_refund_id TEXT UNIQUE REFERENCES affiliate_refund_reservations(refund_id),
    CHECK(affiliate_refund_id IS NULL OR affiliate_refund_id=refund_id),
    FOREIGN KEY(kind,order_id) REFERENCES payment_history_records(kind,id)
) STRICT;
