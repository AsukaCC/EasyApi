CREATE TABLE oidc_oauth_identities (
    identity_id TEXT PRIMARY KEY REFERENCES profile_identity_sources(identity_id) ON DELETE CASCADE,
    lookup_tag BLOB NOT NULL UNIQUE CHECK(length(lookup_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT;

CREATE TABLE legacy_oidc_identity_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    identity_rows INTEGER NOT NULL CHECK(identity_rows>=0)
) STRICT;

-- Imported email identities outside the email/email login namespace can also
-- certify a bound mailbox for upstream's last-sign-in-method check.
CREATE TABLE profile_email_binding_evidence (
    identity_id TEXT PRIMARY KEY REFERENCES profile_email_identities(identity_id) ON DELETE CASCADE
) STRICT;
