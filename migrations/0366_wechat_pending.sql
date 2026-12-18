-- A legacy channel can keep its provider key when its parent identity is
-- normalized by a login on a different channel. Parent identity ID is stable.
CREATE TABLE wechat_channels_new (
    channel_id TEXT PRIMARY KEY,
    identity_id TEXT NOT NULL REFERENCES wechat_oauth_identities(identity_id) ON DELETE CASCADE,
    provider_key TEXT NOT NULL,
    channel_tag BLOB NOT NULL CHECK(length(channel_tag)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    UNIQUE(channel_tag,provider_key)
) STRICT;
INSERT INTO wechat_channels_new SELECT channel_id,identity_id,provider_key,channel_tag,envelope FROM wechat_oauth_channels;
DROP TABLE wechat_oauth_channels;
ALTER TABLE wechat_channels_new RENAME TO wechat_oauth_channels;
CREATE INDEX wechat_oauth_channel_parent ON wechat_oauth_channels(identity_id,provider_key);

CREATE TABLE wechat_oauth_pending (
    session_digest BLOB PRIMARY KEY CHECK(length(session_digest)=32),
    browser_digest BLOB NOT NULL CHECK(length(browser_digest)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    expires_at INTEGER NOT NULL,
    consumed_at INTEGER
) STRICT;
CREATE INDEX wechat_pending_expiry ON wechat_oauth_pending(expires_at);
