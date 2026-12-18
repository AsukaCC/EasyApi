CREATE TABLE payment_feature_settings (
    scope TEXT PRIMARY KEY NOT NULL,
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    visible INTEGER NOT NULL CHECK(visible BETWEEN 0 AND enabled)
) STRICT;

DROP VIEW payment_feature_flags;
CREATE VIEW payment_feature_flags AS
WITH baseline(scope,enabled,visible) AS (
    SELECT 'import:' || source_id, coalesce(json_extract(settings,'$.payment_enabled')='true',0), public_enabled
    FROM certified_payment_config
    UNION ALL
    SELECT 'native',0,0 FROM installation WHERE native_dispatch=1
        AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest)
        AND NOT EXISTS(SELECT 1 FROM legacy_payment_config)
)
SELECT coalesce(s.enabled,b.enabled) AS admin_enabled,
       coalesce(s.visible,b.visible) AS public_enabled, b.scope
FROM baseline b LEFT JOIN payment_feature_settings s USING(scope);
