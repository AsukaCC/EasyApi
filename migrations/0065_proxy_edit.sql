-- An explicit edit addresses a UUID, and two different UUIDs can have the same
-- endpoint. Only a unique match may resolve an identity or alias in a JSON file.
CREATE TABLE edited_proxies (
    id TEXT PRIMARY KEY NOT NULL,
    identity_tag BLOB NOT NULL CHECK(length(identity_tag)=32),
    name TEXT NOT NULL,
    protocol TEXT NOT NULL CHECK(protocol IN ('http','https','socks5','socks5h')),
    host TEXT NOT NULL,
    port INTEGER NOT NULL CHECK(port BETWEEN 1 AND 65535),
    auth_sealed BLOB NOT NULL CHECK(length(auth_sealed)>40),
    status TEXT NOT NULL CHECK(status IN ('active','inactive','expired')),
    expires_at INTEGER,
    fallback_mode TEXT NOT NULL,
    backup_proxy_id TEXT REFERENCES edited_proxies(id),
    expiry_warn_days INTEGER NOT NULL CHECK(expiry_warn_days>=0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;

INSERT INTO edited_proxies SELECT * FROM upstream_proxies;
CREATE TABLE edited_proxy_refs (
    tag BLOB NOT NULL CHECK(length(tag)=32),
    proxy_id TEXT NOT NULL REFERENCES edited_proxies(id) ON DELETE CASCADE,
    PRIMARY KEY(tag,proxy_id)
) STRICT, WITHOUT ROWID;
INSERT INTO edited_proxy_refs SELECT tag,proxy_id FROM upstream_proxy_refs;

-- Keep foreign keys enabled throughout the table replacement. Include archived
-- accounts and copy self-references with the proxies in a single statement.
CREATE TEMP TABLE edit_proxy_bindings (
    account_id TEXT PRIMARY KEY, proxy_id TEXT NOT NULL
) WITHOUT ROWID;
INSERT INTO edit_proxy_bindings SELECT id,proxy_id FROM upstream_accounts WHERE proxy_id IS NOT NULL;
UPDATE upstream_accounts SET proxy_id=NULL WHERE proxy_id IS NOT NULL;
DROP TABLE upstream_proxy_refs;
DROP TABLE upstream_proxies;
ALTER TABLE edited_proxies RENAME TO upstream_proxies;
ALTER TABLE edited_proxy_refs RENAME TO upstream_proxy_refs;
UPDATE upstream_accounts AS a SET proxy_id=b.proxy_id
FROM edit_proxy_bindings AS b WHERE a.id=b.account_id;
DROP TABLE edit_proxy_bindings;
CREATE INDEX upstream_proxy_identity ON upstream_proxies(identity_tag);
CREATE INDEX upstream_proxy_names ON upstream_proxies(name,id);
CREATE INDEX upstream_proxy_status ON upstream_proxies(status,id);

-- Account notifications contain only the affected UUIDs. The proxy update and
-- removal of stale observations commit together with these events.
CREATE TABLE account_scheduler_events (
    id INTEGER PRIMARY KEY,
    event_type TEXT NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE INDEX account_proxy_probe_scan ON upstream_accounts(proxy_id,id)
WHERE account_type='apikey' AND deleted_at IS NULL;
