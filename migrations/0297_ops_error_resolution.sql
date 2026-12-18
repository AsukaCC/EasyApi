-- Include each historical projection so a previously migrated partial archive remains addressable.
CREATE VIEW ops_error_identities AS
SELECT id FROM user_error_events
UNION ALL
SELECT id FROM ops_imported_errors
UNION ALL
SELECT id FROM ops_unowned_count_errors
UNION ALL
SELECT id FROM monitor_imported_errors;

CREATE TABLE ops_error_resolutions (
    id TEXT PRIMARY KEY NOT NULL,
    resolved INTEGER NOT NULL CHECK(resolved IN (0,1)),
    resolved_us INTEGER,
    resolved_by TEXT
) STRICT;

CREATE TRIGGER user_error_events_remove_resolution AFTER DELETE ON user_error_events
WHEN EXISTS (SELECT 1 FROM ops_error_resolutions WHERE id=OLD.id)
BEGIN
    DELETE FROM ops_error_resolutions WHERE id=OLD.id
        AND NOT EXISTS (SELECT 1 FROM ops_error_identities WHERE id=OLD.id);
END;

CREATE TRIGGER ops_imported_errors_remove_resolution AFTER DELETE ON ops_imported_errors
WHEN EXISTS (SELECT 1 FROM ops_error_resolutions WHERE id=OLD.id)
BEGIN
    DELETE FROM ops_error_resolutions WHERE id=OLD.id
        AND NOT EXISTS (SELECT 1 FROM ops_error_identities WHERE id=OLD.id);
END;

CREATE TRIGGER ops_unowned_count_errors_remove_resolution AFTER DELETE ON ops_unowned_count_errors
WHEN EXISTS (SELECT 1 FROM ops_error_resolutions WHERE id=OLD.id)
BEGIN
    DELETE FROM ops_error_resolutions WHERE id=OLD.id
        AND NOT EXISTS (SELECT 1 FROM ops_error_identities WHERE id=OLD.id);
END;
CREATE TRIGGER monitor_imported_errors_remove_resolution AFTER DELETE ON monitor_imported_errors
WHEN EXISTS (SELECT 1 FROM ops_error_resolutions WHERE id=OLD.id)
BEGIN
    DELETE FROM ops_error_resolutions WHERE id=OLD.id
        AND NOT EXISTS (SELECT 1 FROM ops_error_identities WHERE id=OLD.id);
END;
