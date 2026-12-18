CREATE TABLE ticket_payment_refunds (
    id TEXT PRIMARY KEY REFERENCES refund_fund_reservations(refund_id),
    order_id TEXT NOT NULL, user_id TEXT NOT NULL REFERENCES users(id),
    ticket_id TEXT NOT NULL REFERENCES support_tickets(id),
    attempt INTEGER NOT NULL CHECK(attempt>0), status TEXT NOT NULL,
    created_at_us INTEGER NOT NULL, envelope BLOB NOT NULL,
    UNIQUE(ticket_id,attempt)
) STRICT;
CREATE INDEX ticket_payment_refunds_order ON ticket_payment_refunds(order_id,created_at_us DESC,id DESC);
