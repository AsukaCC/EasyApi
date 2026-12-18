CREATE TABLE legacy_passkey_archive (
    kind TEXT NOT NULL CHECK(kind IN ('handle','credential')),
    id TEXT NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    lookup BLOB NOT NULL CHECK(length(lookup)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>=40),
    PRIMARY KEY(kind,id),
    UNIQUE(kind,lookup),
    CHECK(kind<>'handle' OR id=user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX legacy_passkey_owner ON legacy_passkey_archive(user_id,kind);

CREATE TABLE legacy_passkey_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    handles INTEGER NOT NULL CHECK(handles>=0),
    credentials INTEGER NOT NULL CHECK(credentials>=0)
) STRICT;
