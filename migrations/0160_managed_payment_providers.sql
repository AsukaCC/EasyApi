CREATE TABLE managed_payment_providers (
    id TEXT PRIMARY KEY NOT NULL,
    refund_enabled INTEGER NOT NULL CHECK(refund_enabled IN (0,1)),
    allow_user_refund INTEGER NOT NULL CHECK(allow_user_refund BETWEEN 0 AND refund_enabled),
    envelope BLOB NOT NULL
) STRICT;
