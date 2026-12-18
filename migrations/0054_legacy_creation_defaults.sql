-- Only a new, reconciled candidate supplies this row. NULL is unknown, not zero or [].
CREATE TABLE legacy_user_creation_defaults (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    balance_origin TEXT NOT NULL CHECK(balance_origin IN ('pg','deployment','missing_deployment','unsupported')),
    default_balance TEXT, subscriptions TEXT,
    CHECK((balance_origin IN ('pg','deployment')) = (default_balance IS NOT NULL)),
    CHECK(subscriptions IS NULL OR (json_valid(subscriptions) AND json_type(subscriptions)='array'))
) STRICT;

CREATE VIEW effective_user_creation_balance AS
SELECT p.default_balance FROM user_creation_policy p JOIN installation i USING(singleton)
WHERE i.native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest)
UNION ALL
SELECT c.default_balance FROM legacy_user_creation_defaults c JOIN installation i USING(singleton)
JOIN legacy_usage_manifest u USING(singleton,source_id) JOIN legacy_email_identity_manifest e USING(singleton,source_id)
WHERE i.native_dispatch=0 AND c.default_balance IS NOT NULL AND json_array_length(c.subscriptions)=0;
