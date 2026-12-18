CREATE TABLE legacy_account_tiers (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    subscription_tier TEXT
) STRICT, WITHOUT ROWID;

CREATE TRIGGER restore_bound_account_tier AFTER INSERT ON account_import_origins
BEGIN
    UPDATE upstream_account_data SET subscription_tier=coalesce(s.subscription_tier,'')
    FROM legacy_account_tiers s, legacy_account_creation_manifest m
    WHERE upstream_account_data.account_id=NEW.account_id AND m.source_id=NEW.source_id
      AND s.account_id=NEW.source_account_id;
END;
