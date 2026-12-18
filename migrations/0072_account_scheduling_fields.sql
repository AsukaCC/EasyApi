-- PostgreSQL permits signed concurrency and priority on the bulk-update path.
-- SQLx runs this migration in a transaction with foreign keys enabled.
CREATE TEMP TABLE saved_weekly_observation AS SELECT * FROM account_weekly_observation;

CREATE TABLE next_account_data (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    credential_tag BLOB NOT NULL CHECK(length(credential_tag)=32),
    batch_id TEXT NOT NULL, row_index INTEGER NOT NULL CHECK(row_index>=0),
    concurrency INTEGER NOT NULL, priority INTEGER NOT NULL,
    rate_units INTEGER NOT NULL CHECK(rate_units BETWEEN 0 AND 9999999999),
    expires_at INTEGER, auto_pause INTEGER NOT NULL CHECK(auto_pause IN (0,1)),
    status TEXT NOT NULL DEFAULT 'active', schedulable INTEGER NOT NULL DEFAULT 1 CHECK(schedulable IN (0,1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    rate_limited_at INTEGER, rate_limit_reset_at INTEGER, overload_until INTEGER, fable_limit_until INTEGER,
    quota_projection TEXT CHECK(json_valid(quota_projection) OR quota_projection IS NULL),
    temp_unschedulable_until INTEGER,
    load_factor INTEGER CHECK(load_factor BETWEEN 1 AND 10000),
    UNIQUE(batch_id,row_index)
) STRICT;
INSERT INTO next_account_data
    (account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,expires_at,
     auto_pause,status,schedulable,created_at,updated_at,rate_limited_at,rate_limit_reset_at,
     overload_until,fable_limit_until,quota_projection,temp_unschedulable_until)
SELECT account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,expires_at,
       auto_pause,status,schedulable,created_at,updated_at,rate_limited_at,rate_limit_reset_at,
       overload_until,fable_limit_until,quota_projection,temp_unschedulable_until
FROM upstream_account_data;

DROP TABLE upstream_account_data;
ALTER TABLE next_account_data RENAME TO upstream_account_data;
CREATE INDEX upstream_account_identity ON upstream_account_data(credential_tag);
INSERT INTO account_weekly_observation(account_id,used_percent,observed_us,reset_us)
SELECT account_id,used_percent,observed_us,reset_us FROM saved_weekly_observation;
DROP TABLE saved_weekly_observation;
