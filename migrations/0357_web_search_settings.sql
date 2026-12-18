CREATE TABLE web_search_settings (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
) STRICT;
CREATE TABLE web_search_providers (
    kind TEXT PRIMARY KEY CHECK(kind IN ('brave','tavily')),
    position INTEGER NOT NULL UNIQUE,
    key_envelope BLOB, quota_limit INTEGER CHECK(quota_limit>=0),
    subscribed_at INTEGER, expires_at INTEGER, proxy_id TEXT,
    imported_proxy INTEGER NOT NULL DEFAULT 0 CHECK(imported_proxy IN (0,1)),
    proxy_identity BLOB CHECK(length(proxy_identity)=32),
    proxy_endpoint BLOB CHECK(length(proxy_endpoint)=32),
    CHECK((proxy_identity IS NULL)=(proxy_endpoint IS NULL)),
    CHECK(imported_proxy=0 OR proxy_id IS NOT NULL)
) STRICT;
-- The upstream counter follows the provider type across configuration edits.
CREATE TABLE web_search_quota (
    kind TEXT PRIMARY KEY, used INTEGER NOT NULL, expires_ms INTEGER
) STRICT;
