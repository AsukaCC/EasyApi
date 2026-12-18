ALTER TABLE panel_settings ADD COLUMN totp_enabled INTEGER NOT NULL DEFAULT 0 CHECK(totp_enabled IN (0,1));
ALTER TABLE panel_settings ADD COLUMN step_up_enabled INTEGER NOT NULL DEFAULT 0 CHECK(step_up_enabled IN (0,1));
ALTER TABLE auth_sessions ADD COLUMN mfa_verified INTEGER NOT NULL DEFAULT 0 CHECK(mfa_verified IN (0,1));
ALTER TABLE auth_sessions ADD COLUMN step_up_until INTEGER NOT NULL DEFAULT 0;

CREATE TABLE totp_factors (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    sealed BLOB NOT NULL,
    enabled_at INTEGER NOT NULL DEFAULT (unixepoch()),
    last_step INTEGER NOT NULL
) STRICT;
CREATE TABLE totp_setups (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    sid TEXT NOT NULL REFERENCES auth_sessions(sid) ON DELETE CASCADE,
    token_hash BLOB NOT NULL CHECK(length(token_hash)=32),
    sealed BLOB NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
CREATE TABLE totp_logins (
    token_hash BLOB PRIMARY KEY CHECK(length(token_hash)=32),
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_version INTEGER NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
CREATE INDEX totp_login_expiry ON totp_logins(expires);
CREATE INDEX totp_login_user ON totp_logins(user_id);
CREATE TABLE totp_attempts (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    failures INTEGER NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
