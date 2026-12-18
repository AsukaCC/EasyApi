-- Keep operator edits separate from the certified PostgreSQL snapshot.
CREATE TABLE payment_config_overrides (
    scope TEXT NOT NULL,
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY(scope,name)
) STRICT;
CREATE VIEW current_payment_overrides AS
SELECT o.name,o.value FROM payment_config_overrides o JOIN payment_feature_flags f USING(scope);

-- A payment-only edit to the master switch preserves the independent visibility preference.
ALTER TABLE payment_feature_settings ADD COLUMN preferred_visible INTEGER CHECK(preferred_visible IN (0,1));
UPDATE payment_feature_settings SET preferred_visible=visible;
