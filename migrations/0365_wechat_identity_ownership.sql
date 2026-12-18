-- Provider subjects and channel OpenIDs remain in sealed records. The keyed tags
-- are shared across provider keys so that legacy and current namespaces can be queried together.
CREATE TABLE wechat_oauth_identities (
    identity_id TEXT PRIMARY KEY REFERENCES profile_identity_sources(identity_id) ON DELETE CASCADE,
    provider_key TEXT NOT NULL,
    subject_tag BLOB NOT NULL CHECK(length(subject_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    UNIQUE(subject_tag,provider_key),
    UNIQUE(identity_id,provider_key)
) STRICT;

CREATE TABLE wechat_oauth_channels (
    channel_id TEXT PRIMARY KEY,
    identity_id TEXT NOT NULL,
    provider_key TEXT NOT NULL,
    channel_tag BLOB NOT NULL CHECK(length(channel_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    UNIQUE(channel_tag,provider_key),
    FOREIGN KEY(identity_id,provider_key) REFERENCES wechat_oauth_identities(identity_id,provider_key) ON DELETE CASCADE
) STRICT;
CREATE INDEX wechat_oauth_channel_parent ON wechat_oauth_channels(identity_id,provider_key);

CREATE TABLE legacy_wechat_identity_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    identity_rows INTEGER NOT NULL CHECK(identity_rows>=0),
    channel_rows INTEGER NOT NULL CHECK(channel_rows>=0)
) STRICT;
