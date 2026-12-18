CREATE TABLE affiliate_rebate_import (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    policy_rows INTEGER NOT NULL CHECK(policy_rows BETWEEN 0 AND 3),
    profiles INTEGER NOT NULL CHECK(profiles>=0),
    ledger_rows INTEGER NOT NULL CHECK(ledger_rows>=0)
) STRICT;

CREATE VIEW certified_affiliate_rebate_import AS
SELECT r.* FROM affiliate_rebate_import r
JOIN certified_payment_config c USING(singleton,source_id);
