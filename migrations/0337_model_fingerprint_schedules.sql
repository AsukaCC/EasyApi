CREATE TABLE model_fingerprint_schedules (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT UNIQUE REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    source_account_id TEXT UNIQUE REFERENCES legacy_account_creation_times(account_id),
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    options BLOB NOT NULL,
    next_run_us INTEGER NOT NULL,
    CHECK ((account_id IS NULL) <> (source_account_id IS NULL))
) STRICT;
CREATE INDEX fingerprint_schedules_due ON model_fingerprint_schedules(next_run_us,account_id)
    WHERE enabled=1 AND account_id IS NOT NULL;
CREATE TRIGGER bind_model_fingerprint_schedule AFTER INSERT ON account_import_origins
WHEN EXISTS (SELECT 1 FROM legacy_account_creation_manifest WHERE source_id=NEW.source_id)
BEGIN
    UPDATE model_fingerprint_schedules SET account_id=NEW.account_id,source_account_id=NULL
    WHERE source_account_id=NEW.source_account_id;
END;
