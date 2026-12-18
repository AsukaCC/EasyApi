CREATE TABLE refund_recovery_records (
    refund_id TEXT PRIMARY KEY REFERENCES legacy_payment_refunds(id) ON DELETE CASCADE,
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT;
