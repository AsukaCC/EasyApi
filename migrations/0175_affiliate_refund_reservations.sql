CREATE TABLE affiliate_refund_reservations (
    refund_id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'order' CHECK(kind='order'),
    inviter_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    amount TEXT NOT NULL, wallet_target TEXT NOT NULL,
    released INTEGER NOT NULL DEFAULT 0 CHECK(released IN (0,1)),
    FOREIGN KEY(kind,order_id) REFERENCES payment_history_records(kind,id) ON DELETE CASCADE
) STRICT;
CREATE TABLE affiliate_refund_allocations (
    refund_id TEXT NOT NULL REFERENCES affiliate_refund_reservations(refund_id) ON DELETE CASCADE,
    ledger_id TEXT NOT NULL REFERENCES user_affiliate_ledger(id) ON DELETE CASCADE,
    amount TEXT NOT NULL, PRIMARY KEY(refund_id,ledger_id)
) STRICT;
