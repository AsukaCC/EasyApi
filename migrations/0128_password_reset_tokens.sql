CREATE TABLE password_reset_tokens (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    digest BLOB NOT NULL UNIQUE CHECK(length(digest)=32),
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX reset_token_expiry ON password_reset_tokens(expires_at);
CREATE TRIGGER invalidate_reset_token AFTER UPDATE OF email,password_hash,deleted_at ON users
WHEN NEW.email<>OLD.email OR NEW.password_hash<>OLD.password_hash OR NEW.deleted_at IS NOT OLD.deleted_at
BEGIN
    DELETE FROM password_reset_tokens WHERE user_id=NEW.id;
END;
