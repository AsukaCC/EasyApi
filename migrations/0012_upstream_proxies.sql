CREATE TABLE upstream_proxies (
    id TEXT PRIMARY KEY NOT NULL,
    identity_tag BLOB NOT NULL UNIQUE CHECK(length(identity_tag)=32),
    name TEXT NOT NULL,
    protocol TEXT NOT NULL CHECK(protocol IN ('http','https','socks5','socks5h')),
    host TEXT NOT NULL,
    port INTEGER NOT NULL CHECK(port BETWEEN 1 AND 65535),
    auth_sealed BLOB NOT NULL CHECK(length(auth_sealed)>40),
    status TEXT NOT NULL CHECK(status IN ('active','inactive','expired')),
    expires_at INTEGER,
    fallback_mode TEXT NOT NULL,
    backup_proxy_id TEXT REFERENCES upstream_proxies(id),
    expiry_warn_days INTEGER NOT NULL CHECK(expiry_warn_days>=0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
CREATE INDEX upstream_proxy_names ON upstream_proxies(name,id);
CREATE INDEX upstream_proxy_status ON upstream_proxies(status,id);
-- Wire references can include a password. Persist only keyed tags, including legacy aliases.
CREATE TABLE upstream_proxy_refs (
    tag BLOB PRIMARY KEY NOT NULL CHECK(length(tag)=32),
    proxy_id TEXT NOT NULL REFERENCES upstream_proxies(id) ON DELETE CASCADE
) STRICT;
-- Account identities and their primary proxy assignment, independent from panel users.
CREATE TABLE upstream_accounts (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    account_type TEXT NOT NULL,
    proxy_id TEXT REFERENCES upstream_proxies(id),
    deleted_at TEXT
) STRICT;
CREATE INDEX upstream_accounts_by_proxy ON upstream_accounts(proxy_id) WHERE deleted_at IS NULL;
