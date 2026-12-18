CREATE TABLE legacy_account_deadlines (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    limited_us INTEGER,
    reset_us INTEGER,
    overload_us INTEGER
) STRICT, WITHOUT ROWID;

-- Apply a source snapshot only on the first binding. A receipt replay must
-- preserve any subsequent clear or new limit recorded by the target.
CREATE TRIGGER restore_bound_account_deadlines AFTER INSERT ON account_import_origins
BEGIN
    UPDATE upstream_account_data SET
        rate_limited_at = d.limited_us / 1000000 - (d.limited_us % 1000000 < 0),
        rate_limit_reset_at = d.reset_us / 1000000 + (d.reset_us % 1000000 > 0),
        overload_until = d.overload_us / 1000000 + (d.overload_us % 1000000 > 0)
    FROM legacy_account_deadlines d, legacy_account_creation_manifest m
    WHERE upstream_account_data.account_id = NEW.account_id
      AND m.source_id = NEW.source_id AND d.account_id = NEW.source_account_id;
END;
