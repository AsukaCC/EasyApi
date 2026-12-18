-- NULL awaits envelope backfill; an empty string denotes an unrecognized tier.
ALTER TABLE upstream_account_data ADD COLUMN subscription_tier TEXT;
CREATE INDEX upstream_data_by_tier ON upstream_account_data(subscription_tier,account_id);
