-- Preserve source metadata and timestamps when an operator repairs a sign-in method.
CREATE TABLE email_identity_documents (
    identity_id TEXT PRIMARY KEY REFERENCES profile_email_identities(identity_id) ON DELETE CASCADE,
    lookup_tag BLOB NOT NULL UNIQUE CHECK(length(lookup_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT;

CREATE TABLE admin_identity_channels (
    channel_id TEXT PRIMARY KEY,
    email_identity_id TEXT REFERENCES profile_email_identities(identity_id) ON DELETE CASCADE,
    connect_identity_id TEXT REFERENCES profile_identity_sources(identity_id) ON DELETE CASCADE,
    lookup_tag BLOB NOT NULL UNIQUE CHECK(length(lookup_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    CHECK ((email_identity_id IS NULL) <> (connect_identity_id IS NULL))
) STRICT;
CREATE INDEX admin_channels_by_email ON admin_identity_channels(email_identity_id);
CREATE INDEX admin_channels_by_connect ON admin_identity_channels(connect_identity_id);
CREATE TRIGGER remove_login_identity_profile AFTER DELETE ON email_login_identities
BEGIN
    DELETE FROM profile_email_identities WHERE identity_id=OLD.identity_id AND login_identity=1;
END;

CREATE TABLE legacy_admin_identity_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    email_rows INTEGER NOT NULL CHECK(email_rows>=0),
    channel_rows INTEGER NOT NULL CHECK(channel_rows>=0)
) STRICT;
