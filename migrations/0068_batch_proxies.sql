-- The legacy batch handler accepts any stored protocol and PostgreSQL int4 port.
CREATE TABLE batch_proxies (
    id TEXT PRIMARY KEY NOT NULL,
    identity_tag BLOB NOT NULL CHECK(length(identity_tag)=32),
    name TEXT NOT NULL,
    protocol TEXT NOT NULL CHECK(length(CAST(protocol AS BLOB)) BETWEEN 1 AND 20),
    host TEXT NOT NULL,
    port INTEGER NOT NULL CHECK(port BETWEEN -2147483648 AND 2147483647),
    auth_sealed BLOB NOT NULL CHECK(length(auth_sealed)>40),
    status TEXT NOT NULL CHECK(status IN ('active','inactive','expired')),
    expires_at INTEGER,
    fallback_mode TEXT NOT NULL,
    backup_proxy_id TEXT REFERENCES batch_proxies(id),
    expiry_warn_days INTEGER NOT NULL CHECK(expiry_warn_days>=0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted_at TEXT
) STRICT;

INSERT INTO batch_proxies SELECT * FROM upstream_proxies;
CREATE TABLE batch_proxy_refs (
    tag BLOB NOT NULL CHECK(length(tag)=32),
    proxy_id TEXT NOT NULL REFERENCES batch_proxies(id) ON DELETE CASCADE,
    PRIMARY KEY(tag,proxy_id)
) STRICT, WITHOUT ROWID;
INSERT INTO batch_proxy_refs SELECT tag,proxy_id FROM upstream_proxy_refs;

CREATE TABLE batch_latency (
    proxy_id TEXT PRIMARY KEY REFERENCES batch_proxies(id),
    observation TEXT NOT NULL CHECK(json_valid(observation)),
    timezone TEXT NOT NULL
) STRICT, WITHOUT ROWID;
INSERT INTO batch_latency SELECT proxy_id,observation,timezone FROM proxy_latency;
DROP VIEW current_upstream_proxy_refs;
DROP VIEW current_upstream_proxies;
DROP TABLE proxy_latency;

-- Keep foreign keys enabled throughout the table replacement. Include archived
-- accounts and copy self-references with the proxies in a single statement.
CREATE TEMP TABLE edit_proxy_bindings (
    account_id TEXT PRIMARY KEY, proxy_id TEXT NOT NULL
) WITHOUT ROWID;
INSERT INTO edit_proxy_bindings SELECT id,proxy_id FROM upstream_accounts WHERE proxy_id IS NOT NULL;
UPDATE upstream_accounts SET proxy_id=NULL WHERE proxy_id IS NOT NULL;
DROP TABLE upstream_proxy_refs;
DROP TABLE upstream_proxies;
ALTER TABLE batch_proxies RENAME TO upstream_proxies;
ALTER TABLE batch_proxy_refs RENAME TO upstream_proxy_refs;
ALTER TABLE batch_latency RENAME TO proxy_latency;
UPDATE upstream_accounts AS a SET proxy_id=b.proxy_id
FROM edit_proxy_bindings AS b WHERE a.id=b.account_id;
DROP TABLE edit_proxy_bindings;
CREATE INDEX upstream_proxy_identity ON upstream_proxies(identity_tag);
CREATE INDEX upstream_proxy_names ON upstream_proxies(name,id);
CREATE INDEX upstream_proxy_status ON upstream_proxies(status,id);

-- Existing encrypted credentials get an equality tag on first use of that host and port.
ALTER TABLE upstream_proxies ADD COLUMN auth_match_tag BLOB CHECK(length(auth_match_tag)=32);
CREATE INDEX current_proxy_batch_match ON upstream_proxies(host,port,auth_match_tag)
    WHERE deleted_at IS NULL;

CREATE VIEW current_upstream_proxies AS
    SELECT * FROM upstream_proxies WHERE deleted_at IS NULL;

CREATE VIEW current_upstream_proxy_refs AS
    SELECT r.tag, r.proxy_id FROM upstream_proxy_refs r
    JOIN current_upstream_proxies p ON p.id = r.proxy_id;
CREATE TRIGGER invalidate_proxy_latency AFTER UPDATE OF identity_tag,deleted_at ON upstream_proxies
WHEN NEW.identity_tag != OLD.identity_tag OR NEW.deleted_at IS NOT OLD.deleted_at
BEGIN
    DELETE FROM proxy_latency WHERE proxy_id=OLD.id;
END;
