CREATE TABLE user_provider_default_grants (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider_type TEXT NOT NULL CHECK(provider_type IN ('email','linuxdo','wechat','oidc','github','google','dingtalk')),
    grant_reason TEXT NOT NULL CHECK(grant_reason IN ('signup','first_bind')),
    granted_us INTEGER NOT NULL,
    created_us INTEGER NOT NULL,
    UNIQUE(user_id,provider_type,grant_reason)
) STRICT;

CREATE TABLE legacy_provider_grant_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0)
) STRICT;
