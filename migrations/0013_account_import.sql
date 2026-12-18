CREATE TABLE upstream_account_data (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    credential_tag BLOB NOT NULL CHECK(length(credential_tag)=32),
    batch_id TEXT NOT NULL, row_index INTEGER NOT NULL CHECK(row_index>=0),
    concurrency INTEGER NOT NULL CHECK(concurrency>=0), priority INTEGER NOT NULL CHECK(priority>=0),
    rate_units INTEGER NOT NULL CHECK(rate_units BETWEEN 0 AND 9999999999),
    expires_at INTEGER, auto_pause INTEGER NOT NULL CHECK(auto_pause IN (0,1)),
    status TEXT NOT NULL DEFAULT 'active', schedulable INTEGER NOT NULL DEFAULT 1 CHECK(schedulable IN (0,1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    UNIQUE(batch_id,row_index)
) STRICT;
CREATE INDEX upstream_account_identity ON upstream_account_data(credential_tag);
CREATE INDEX upstream_account_list ON upstream_accounts(name,id) WHERE deleted_at IS NULL;
CREATE TABLE upstream_account_groups (
    account_id TEXT NOT NULL REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL REFERENCES groups(id), PRIMARY KEY(account_id,group_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE account_import_receipts (
    admin_id TEXT NOT NULL REFERENCES users(id), request_tag BLOB NOT NULL CHECK(length(request_tag)=32),
    payload_tag BLOB NOT NULL CHECK(length(payload_tag)=32), outcome TEXT NOT NULL CHECK(json_valid(outcome)),
    expires_at INTEGER NOT NULL, PRIMARY KEY(admin_id,request_tag)
) STRICT, WITHOUT ROWID;
CREATE INDEX account_import_receipt_expiry ON account_import_receipts(expires_at);
