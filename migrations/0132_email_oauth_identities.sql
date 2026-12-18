CREATE TABLE email_oauth_identities (
    identity_id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider_type TEXT NOT NULL CHECK(provider_type IN ('github','google')),
    provider_key TEXT NOT NULL,
    provider_subject TEXT NOT NULL,
    verified_at TEXT,
    UNIQUE(provider_type,provider_key,provider_subject)
) STRICT;
CREATE INDEX email_oauth_identities_user ON email_oauth_identities(user_id);
