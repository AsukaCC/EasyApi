ALTER TABLE ticket_payment_refunds ADD COLUMN next_check_us INTEGER NOT NULL DEFAULT 0;
CREATE INDEX ticket_refunds_due ON ticket_payment_refunds(next_check_us,id)
    WHERE status IN ('RESERVED','SUBMITTING','PENDING');
CREATE UNIQUE INDEX ticket_refunds_pending_order ON ticket_payment_refunds(order_id)
    WHERE status IN ('RESERVED','SUBMITTING','PENDING');
