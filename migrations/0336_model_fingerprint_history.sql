-- Imported rows can only become visible through an explicit source/account binding.
CREATE TABLE model_fingerprint_runs (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    source_account_id TEXT REFERENCES legacy_account_creation_times(account_id),
    started_us INTEGER NOT NULL,
    snapshot BLOB NOT NULL,
    CHECK ((account_id IS NULL) <> (source_account_id IS NULL))
) STRICT;
CREATE INDEX fingerprint_runs_by_account ON model_fingerprint_runs(account_id,started_us DESC,id DESC);
CREATE INDEX fingerprint_runs_by_source ON model_fingerprint_runs(source_account_id) WHERE source_account_id IS NOT NULL;
CREATE INDEX fingerprint_runs_expiry ON model_fingerprint_runs(started_us);
CREATE TRIGGER bind_model_fingerprint_history AFTER INSERT ON account_import_origins
WHEN EXISTS (SELECT 1 FROM legacy_account_creation_manifest WHERE source_id=NEW.source_id)
BEGIN
    UPDATE model_fingerprint_runs SET account_id=NEW.account_id,source_account_id=NULL
    WHERE source_account_id=NEW.source_account_id;
END;
