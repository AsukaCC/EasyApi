CREATE TABLE profile_email_identities (
    identity_id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider_key TEXT NOT NULL,
    subject TEXT NOT NULL,
    display_email TEXT NOT NULL,
    verified_at TEXT,
    sort_time TEXT NOT NULL,
    login_identity INTEGER NOT NULL CHECK(login_identity IN (0,1))
) STRICT;
CREATE INDEX profile_email_identity_owner ON profile_email_identities(user_id);
