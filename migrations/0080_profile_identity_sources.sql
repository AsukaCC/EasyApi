CREATE TABLE profile_identity_sources (
    identity_id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK(provider IN ('oidc','wechat','dingtalk','linuxdo')),
    provider_key TEXT NOT NULL,
    sort_time_us INTEGER NOT NULL,
    display_name_hash BLOB NOT NULL CHECK(length(display_name_hash)=32),
    avatar_url_hash BLOB NOT NULL CHECK(length(avatar_url_hash)=32)
) STRICT;
CREATE INDEX profile_identity_source_owner
    ON profile_identity_sources(user_id,provider,sort_time_us DESC,provider_key,identity_id);
