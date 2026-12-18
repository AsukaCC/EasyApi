CREATE TABLE personal_keys (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    group_id TEXT REFERENCES groups(id),
    name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    lookup BLOB UNIQUE,
    envelope BLOB,
    policy TEXT NOT NULL CHECK(json_valid(policy)),
    expires_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    CHECK ((deleted_at IS NULL AND lookup IS NOT NULL AND length(lookup)=32 AND envelope IS NOT NULL AND length(envelope)>40)
        OR (deleted_at IS NOT NULL AND lookup IS NULL AND envelope IS NULL))
) STRICT;
CREATE INDEX personal_keys_owner ON personal_keys(user_id,created_at,id) WHERE deleted_at IS NULL;
CREATE TABLE key_create_limits (
    user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),
    creates INTEGER NOT NULL DEFAULT 0, create_until INTEGER NOT NULL DEFAULT 0,
    collisions INTEGER NOT NULL DEFAULT 0, collision_until INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE key_create_receipts (
    user_id TEXT NOT NULL REFERENCES users(id), token_hash BLOB NOT NULL, payload_hash BLOB NOT NULL,
    key_id TEXT NOT NULL REFERENCES personal_keys(id), expires INTEGER NOT NULL,
    PRIMARY KEY(user_id,token_hash)
) STRICT;
CREATE INDEX key_receipt_expiry ON key_create_receipts(expires);
