-- The source stores account, user and key occupancy in independent sorted sets.
-- A sampled lease can outlive its call mapping. It grants no sideband access.
CREATE TABLE live_slot_inventory_source (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL
) STRICT;

CREATE TABLE live_imported_slots (
    dimension TEXT NOT NULL CHECK(dimension IN ('account','user','api_key')),
    principal_id TEXT NOT NULL,
    lease_hash BLOB NOT NULL CHECK(length(lease_hash)=32),
    until_ms INTEGER NOT NULL CHECK(until_ms>0),
    PRIMARY KEY(dimension,principal_id,lease_hash)
) STRICT, WITHOUT ROWID;

DROP VIEW live_concurrency_slots;
CREATE VIEW live_concurrency_slots AS
    SELECT user_id,key_id,call_hash AS slot,lease_until_ms AS until_ms
    FROM live_call_identities WHERE closed_ms IS NULL AND ended_mapping_until_ms IS NULL AND source_mapping_until_ms IS NULL
    UNION ALL
    SELECT user_id,key_id,hex(source_lease_hash),source_lease_until_ms
    FROM live_call_identities WHERE closed_ms IS NULL AND source_lease_hash IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM live_slot_inventory_source)
    UNION ALL
    SELECT principal_id,NULL,hex(lease_hash),until_ms
    FROM live_imported_slots WHERE dimension='user';

CREATE VIEW live_key_concurrency_slots AS
    SELECT user_id,key_id,slot,until_ms FROM live_concurrency_slots WHERE key_id IS NOT NULL
    UNION ALL
    SELECT k.user_id,k.id,hex(s.lease_hash),s.until_ms
    FROM live_imported_slots s JOIN personal_keys k ON k.id=s.principal_id
    WHERE s.dimension='api_key';

DROP VIEW live_bound_account_load;
CREATE VIEW live_bound_account_load AS
SELECT b.account_id,count(DISTINCT s.slot) AS occupied
FROM (
    SELECT l.source_account_id AS principal_id,l.source_lease_hash AS slot,l.source_lease_until_ms AS until_ms,m.source_id
    FROM live_call_identities l CROSS JOIN legacy_account_creation_manifest m
    WHERE l.closed_ms IS NULL AND l.source_lease_hash IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM live_slot_inventory_source)
    UNION ALL
    SELECT s.principal_id,s.lease_hash,s.until_ms,m.source_id
    FROM live_imported_slots s CROSS JOIN live_slot_inventory_source m WHERE s.dimension='account'
) s JOIN account_import_origins b ON b.source_account_id=s.principal_id AND b.source_id=s.source_id
WHERE s.until_ms>CAST(round(unixepoch('subsec')*1000) AS INTEGER)
GROUP BY b.account_id;

CREATE INDEX live_slot_inventory_expiry ON live_imported_slots(until_ms);
CREATE INDEX live_closed_retention ON live_call_identities(closed_ms) WHERE closed_ms IS NOT NULL;
