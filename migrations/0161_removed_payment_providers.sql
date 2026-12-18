CREATE TABLE removed_payment_providers (
    source_id TEXT NOT NULL, id TEXT NOT NULL, enabled_stripe INTEGER NOT NULL CHECK(enabled_stripe IN (0,1)),
    PRIMARY KEY(source_id,id)
) STRICT;
