ALTER TABLE upstream_account_data ADD COLUMN passive_observed_us INTEGER;

UPDATE upstream_account_data AS d SET passive_observed_us=s.observed_us
FROM account_session_samples s WHERE d.account_id=s.account_id;
