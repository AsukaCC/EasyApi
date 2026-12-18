-- Envelopes keep the historical timestamps private. Inspect each existing or imported record once,
-- then revisit only those with a live operation or a committed object cleanup to finish.
CREATE TABLE backup_recovery (
    record_id TEXT PRIMARY KEY REFERENCES backup_records(id) ON DELETE CASCADE,
    check_at INTEGER NOT NULL DEFAULT 0,
    cleanup INTEGER NOT NULL DEFAULT 0 CHECK(cleanup IN (0,1))
) STRICT;
CREATE INDEX backup_recovery_due ON backup_recovery(check_at, record_id);
INSERT INTO backup_recovery(record_id) SELECT id FROM backup_records;
CREATE TRIGGER backup_recovery_insert AFTER INSERT ON backup_records BEGIN
    INSERT INTO backup_recovery(record_id) VALUES(NEW.id);
END;
