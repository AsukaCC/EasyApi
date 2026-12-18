CREATE TABLE legacy_account_scheduling (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    status TEXT NOT NULL,
    schedulable INTEGER NOT NULL CHECK(schedulable IN (0,1)),
    temp_until_us INTEGER
) STRICT, WITHOUT ROWID;

CREATE TRIGGER restore_bound_account_scheduling AFTER INSERT ON account_import_origins
BEGIN
    UPDATE upstream_account_data SET
        status = s.status,
        schedulable = s.schedulable,
        temp_unschedulable_until = s.temp_until_us / 1000000 + (s.temp_until_us % 1000000 > 0)
    FROM legacy_account_scheduling s, legacy_account_creation_manifest m
    WHERE upstream_account_data.account_id = NEW.account_id
      AND m.source_id = NEW.source_id AND s.account_id = NEW.source_account_id;
END;
