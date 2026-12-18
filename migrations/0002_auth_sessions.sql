ALTER TABLE users ADD COLUMN token_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN totp_enabled INTEGER NOT NULL DEFAULT 0 CHECK(totp_enabled IN (0,1));
ALTER TABLE users ADD COLUMN username TEXT NOT NULL DEFAULT '';
ALTER TABLE users ADD COLUMN concurrency INTEGER NOT NULL DEFAULT 5 CHECK(concurrency >= 0);
ALTER TABLE users ADD COLUMN rpm_limit INTEGER NOT NULL DEFAULT 0 CHECK(rpm_limit >= 0);

CREATE TABLE auth_sessions (
    sid TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_version INTEGER NOT NULL,
    refresh_hash BLOB UNIQUE NOT NULL CHECK(length(refresh_hash)=32),
    refresh_expires INTEGER NOT NULL
) STRICT;
CREATE INDEX sessions_by_user ON auth_sessions(user_id);
CREATE INDEX sessions_by_expiry ON auth_sessions(refresh_expires);

CREATE TRIGGER revoke_on_identity_change AFTER UPDATE OF email,password_hash,role,status,deleted_at,totp_enabled ON users
WHEN NEW.email <> OLD.email OR NEW.password_hash <> OLD.password_hash OR NEW.role <> OLD.role
  OR NEW.status <> OLD.status OR NEW.deleted_at IS NOT OLD.deleted_at OR NEW.totp_enabled <> OLD.totp_enabled
BEGIN
    UPDATE users SET token_version=token_version+1 WHERE id=NEW.id;
    DELETE FROM auth_sessions WHERE user_id=NEW.id;
END;
