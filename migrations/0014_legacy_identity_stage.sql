-- Offline only: natural identifiers and provider metadata stay in authenticated ciphertext.
CREATE TABLE legacy_identity_stage (
    source_id TEXT NOT NULL,
    identity_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    lookup_tag BLOB NOT NULL UNIQUE CHECK(length(lookup_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    PRIMARY KEY(source_id,identity_id),
    FOREIGN KEY(source_id,user_id) REFERENCES legacy_user_stage(source_id,user_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_identity_channel_stage (
    source_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    identity_id TEXT NOT NULL,
    lookup_tag BLOB NOT NULL UNIQUE CHECK(length(lookup_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    PRIMARY KEY(source_id,channel_id),
    FOREIGN KEY(source_id,identity_id) REFERENCES legacy_identity_stage(source_id,identity_id)
) STRICT, WITHOUT ROWID;
