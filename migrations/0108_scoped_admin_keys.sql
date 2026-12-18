CREATE TABLE scoped_admin_api_keys (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL, key_prefix TEXT NOT NULL,
    key_hash TEXT NOT NULL, enabled INTEGER NOT NULL CHECK(enabled IN (0,1)), expires_us INTEGER,
    allowed_ips TEXT NOT NULL CHECK(json_valid(allowed_ips)), policy TEXT NOT NULL CHECK(json_valid(policy)),
    created_by TEXT NOT NULL REFERENCES users(id), created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL,
    last_used_us INTEGER, last_used_ip TEXT NOT NULL, revoked_us INTEGER, deleted_us INTEGER
) STRICT, WITHOUT ROWID;
CREATE INDEX scoped_admin_keys_list ON scoped_admin_api_keys(created_us DESC) WHERE deleted_us IS NULL;
