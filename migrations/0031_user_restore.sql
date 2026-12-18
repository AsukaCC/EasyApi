-- Only the email/email namespace; OAuth bindings stay in encrypted staging.
CREATE TABLE email_login_identities (
    subject TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    identity_id TEXT UNIQUE NOT NULL, verified_at TEXT, source TEXT NOT NULL
) STRICT;
CREATE INDEX email_login_identity_owner ON email_login_identities(user_id);
-- Never certify ownership when upgrading an older candidate in place.
CREATE TABLE legacy_email_identity_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    source_rows INTEGER NOT NULL CHECK(source_rows>=0)
) STRICT;
CREATE TABLE user_restore_audit (
    id INTEGER PRIMARY KEY, actor_id TEXT NOT NULL, user_id TEXT NOT NULL,
    restored_at TEXT NOT NULL
) STRICT;
