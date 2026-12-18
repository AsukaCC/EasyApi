CREATE TABLE passkey_handles (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    envelope BLOB NOT NULL
) STRICT;

CREATE TABLE passkey_credentials (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    lookup BLOB NOT NULL UNIQUE CHECK(length(lookup)=32),
    name TEXT NOT NULL,
    envelope BLOB NOT NULL,
    backup INTEGER NOT NULL CHECK(backup IN (0,1)),
    created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    last_used_at TEXT
) STRICT;
CREATE INDEX passkey_credentials_owner ON passkey_credentials(user_id);

CREATE TABLE passkey_registrations (
    digest BLOB PRIMARY KEY CHECK(length(digest)=32),
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    envelope BLOB NOT NULL,
    expires INTEGER NOT NULL DEFAULT(unixepoch()+300)
) STRICT;
CREATE INDEX passkey_registration_expiry ON passkey_registrations(expires);
