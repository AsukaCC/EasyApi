ALTER TABLE passkey_credentials ADD COLUMN clone_warning INTEGER NOT NULL DEFAULT 0 CHECK(clone_warning IN (0,1));

CREATE TABLE legacy_passkey_login_state (
    kind TEXT NOT NULL DEFAULT 'credential' CHECK(kind='credential'),
    id TEXT PRIMARY KEY,
    counter INTEGER NOT NULL CHECK(counter BETWEEN 0 AND 4294967295),
    backup INTEGER NOT NULL CHECK(backup IN (0,1)),
    clone_warning INTEGER NOT NULL CHECK(clone_warning IN (0,1)),
    last_used_at TEXT NOT NULL,
    FOREIGN KEY(kind,id) REFERENCES legacy_passkey_archive(kind,id) ON DELETE CASCADE
) STRICT;
