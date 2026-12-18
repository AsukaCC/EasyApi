-- Do not invent profile data for a legacy candidate built before this projection.
CREATE TABLE user_directory_profiles (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    notes TEXT NOT NULL DEFAULT '', last_active_at TEXT,
    notify_enabled INTEGER NOT NULL DEFAULT 1 CHECK(notify_enabled IN (0,1)),
    threshold_type TEXT NOT NULL DEFAULT 'fixed', threshold_value TEXT,
    notice_emails TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(notice_emails))
) STRICT;
INSERT INTO user_directory_profiles(user_id) SELECT id FROM users
WHERE EXISTS(SELECT 1 FROM installation WHERE singleton=1 AND native_dispatch=1);
CREATE TRIGGER create_directory_profile AFTER INSERT ON users BEGIN
    INSERT INTO user_directory_profiles(user_id) VALUES(NEW.id);
END;
CREATE INDEX users_current_directory ON users(created_at,id) WHERE deleted_at IS NULL;
CREATE INDEX users_archived_directory ON users(deleted_at,id) WHERE deleted_at IS NOT NULL;
