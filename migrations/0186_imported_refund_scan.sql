CREATE INDEX legacy_refund_scan ON legacy_payment_refunds(created_at_us, id)
WHERE status IN ('RESERVED','SUBMITTING','PENDING');
