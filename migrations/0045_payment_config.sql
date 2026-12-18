-- Import only settings used by the admin DTO, never the provider credential map.
CREATE TABLE legacy_payment_config (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    settings TEXT NOT NULL CHECK(json_valid(settings) AND json_type(settings)='object'),
    stripe_publishable_key TEXT NOT NULL, stripe_instances INTEGER NOT NULL CHECK(stripe_instances>=0),
    public_enabled INTEGER NOT NULL CHECK(public_enabled IN (0,1))
) STRICT;

CREATE VIEW certified_payment_config AS
SELECT c.* FROM legacy_payment_config c
JOIN installation i USING(singleton)
JOIN legacy_usage_manifest u USING(singleton)
JOIN legacy_grant_manifest g USING(singleton)
JOIN legacy_hold_manifest h USING(singleton)
JOIN legacy_payment_order_manifest o USING(singleton)
WHERE i.native_dispatch=0 AND u.source_id=c.source_id AND g.source_id=c.source_id
 AND h.source_id=c.source_id AND o.source_id=c.source_id
 -- Include the Unicode White_Space set used by Go strings.TrimSpace.
 AND c.public_enabled = (coalesce(json_extract(c.settings,'$.payment_enabled')='true',0) AND
   (coalesce(trim(json_extract(c.settings,'$.payment_user_visible'),char(9,10,11,12,13,32,133,160,5760,8192,8193,8194,8195,8196,8197,8198,8199,8200,8201,8202,8232,8233,8239,8287,12288)),'')=''
    OR json_extract(c.settings,'$.payment_user_visible')='true'));

CREATE VIEW payment_feature_flags AS
SELECT coalesce(json_extract(settings,'$.payment_enabled')='true',0) AS admin_enabled, public_enabled
FROM certified_payment_config
UNION ALL SELECT 0,0 FROM installation i WHERE i.native_dispatch=1
 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config);
