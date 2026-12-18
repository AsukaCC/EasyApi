-- Keep the reconciled source defaults intact after an administrator edits the live settings.
DROP VIEW effective_user_creation_policy;
CREATE VIEW effective_user_creation_policy AS
WITH baseline AS (
    SELECT p.default_balance, p.subscriptions
    FROM user_creation_policy p JOIN installation i USING (singleton)
    WHERE i.native_dispatch=1 AND NOT EXISTS (SELECT 1 FROM legacy_usage_manifest)
    UNION ALL
    SELECT c.default_balance, c.subscriptions
    FROM legacy_user_creation_defaults c JOIN installation i USING (singleton)
    JOIN legacy_usage_manifest u USING (singleton, source_id)
    JOIN legacy_email_identity_manifest e USING (singleton, source_id)
    WHERE i.native_dispatch=0 AND c.default_balance IS NOT NULL AND c.subscriptions IS NOT NULL
)
SELECT coalesce((SELECT value FROM registration_settings WHERE name='default_balance'), default_balance) AS default_balance,
       coalesce((SELECT value FROM registration_settings WHERE name='default_subscriptions'), subscriptions) AS subscriptions
FROM baseline;

DROP VIEW effective_user_creation_balance;
CREATE VIEW effective_user_creation_balance AS
SELECT p.default_balance FROM effective_user_creation_policy p, installation i
WHERE i.native_dispatch=1 OR json_array_length(p.subscriptions)=0;
