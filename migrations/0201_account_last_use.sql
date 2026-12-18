ALTER TABLE upstream_account_data ADD COLUMN last_used_us INTEGER;

UPDATE upstream_account_data AS d SET last_used_us=(
    SELECT max(measured_us) FROM message_calls WHERE account_id=d.account_id AND state='settled'
);
CREATE INDEX upstream_accounts_last_used ON upstream_account_data(last_used_us,account_id);

CREATE TRIGGER record_account_last_use AFTER UPDATE OF state ON message_calls
WHEN NEW.state='settled' AND OLD.state<>'settled'
BEGIN
    UPDATE upstream_account_data SET last_used_us=NEW.measured_us WHERE account_id=NEW.account_id
      AND (last_used_us IS NULL OR last_used_us<NEW.measured_us);
END;

CREATE TABLE legacy_account_load (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    last_used_us INTEGER,
    load_factor INTEGER CHECK(load_factor BETWEEN 1 AND 10000)
) STRICT, WITHOUT ROWID;

CREATE TRIGGER restore_bound_account_load AFTER INSERT ON account_import_origins
BEGIN
    UPDATE upstream_account_data SET last_used_us=s.last_used_us,load_factor=s.load_factor
    FROM legacy_account_load s, legacy_account_creation_manifest m
    WHERE upstream_account_data.account_id=NEW.account_id AND m.source_id=NEW.source_id
      AND s.account_id=NEW.source_account_id;
END;
