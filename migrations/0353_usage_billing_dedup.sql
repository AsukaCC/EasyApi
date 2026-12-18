-- Only hot keys participate in the expiry index. Archived identities stay addressable.
CREATE TABLE usage_billing_keys (
    key_id TEXT NOT NULL, request_tag BLOB NOT NULL CHECK(length(request_tag)=32),
    fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
    source TEXT NOT NULL, source_row_id TEXT, receipt_id TEXT,
    live_us INTEGER, archive_created_us INTEGER, archived_us INTEGER,
    PRIMARY KEY(key_id,request_tag),
    CHECK(live_us IS NOT NULL OR archived_us IS NOT NULL),
    CHECK((archive_created_us IS NULL)=(archived_us IS NULL)),
    CHECK((source='')=(receipt_id IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX usage_billing_hot_expiry ON usage_billing_keys(source,live_us) WHERE live_us IS NOT NULL;

CREATE TABLE legacy_usage_billing_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    identities INTEGER NOT NULL CHECK(identities>=0),
    live_rows INTEGER CHECK(live_rows>=0), archived_rows INTEGER CHECK(archived_rows>=0)
) STRICT;
CREATE TABLE dashboard_billing_retention (
    scope TEXT PRIMARY KEY, cutoff_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE usage_billing_backfill (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), after_id TEXT NOT NULL
) STRICT;
INSERT INTO usage_billing_backfill SELECT 1,'' WHERE EXISTS(SELECT 1 FROM message_calls WHERE state='settled');
