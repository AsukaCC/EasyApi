-- Retain the two independently observed source deadlines. An imported
-- mapping without a witnessed Redis slot owns no concurrency capacity.
ALTER TABLE live_call_identities ADD COLUMN source_mapping_until_ms INTEGER
    CHECK (source_mapping_until_ms IS NULL OR
        (source_mapping_until_ms > created_ms AND ended_mapping_until_ms IS NULL AND heartbeat_ms IS NULL));
ALTER TABLE live_call_identities ADD COLUMN source_account_id TEXT
    CHECK ((source_account_id IS NULL) = (source_mapping_until_ms IS NULL));
ALTER TABLE live_call_identities ADD COLUMN source_lease_hash BLOB
    CHECK (source_lease_hash IS NULL OR (length(source_lease_hash)=32 AND source_mapping_until_ms IS NOT NULL));
ALTER TABLE live_call_identities ADD COLUMN source_lease_until_ms INTEGER
    CHECK ((source_lease_hash IS NULL) = (source_lease_until_ms IS NULL)
        AND (source_lease_until_ms IS NULL OR
            (source_lease_until_ms <= expires_ms AND source_lease_until_ms <= source_mapping_until_ms)));

CREATE TRIGGER live_source_deadlines_immutable BEFORE UPDATE ON live_call_identities
WHEN NEW.source_mapping_until_ms IS NOT OLD.source_mapping_until_ms
    OR NEW.source_account_id IS NOT OLD.source_account_id
    OR NEW.source_lease_until_ms IS NOT OLD.source_lease_until_ms
    OR NEW.source_lease_hash IS NOT OLD.source_lease_hash
BEGIN SELECT RAISE(ABORT,'source Live lease is immutable'); END;

CREATE VIEW live_concurrency_slots AS
    SELECT user_id,key_id,call_hash AS slot,lease_until_ms AS until_ms
    FROM live_call_identities WHERE closed_ms IS NULL AND ended_mapping_until_ms IS NULL AND source_mapping_until_ms IS NULL
    UNION ALL
    SELECT user_id,key_id,hex(source_lease_hash),source_lease_until_ms
    FROM live_call_identities WHERE closed_ms IS NULL AND source_lease_hash IS NOT NULL;

CREATE INDEX live_source_owner_lease ON live_call_identities(user_id,source_lease_until_ms,key_id)
    WHERE closed_ms IS NULL AND source_lease_hash IS NOT NULL;

CREATE INDEX live_source_account_lease ON live_call_identities(source_account_id,source_lease_until_ms)
    WHERE closed_ms IS NULL AND source_lease_hash IS NOT NULL;

-- Account management can bind an imported account after the directory cutover.
-- A source ID alone never grants a slot on a local account with the same ID.
CREATE VIEW live_bound_account_load AS
SELECT b.account_id, count(DISTINCT l.source_lease_hash) AS occupied
FROM account_import_origins b JOIN legacy_account_creation_manifest m ON m.source_id=b.source_id
JOIN live_call_identities l ON l.source_account_id=b.source_account_id
WHERE l.closed_ms IS NULL AND l.source_lease_hash IS NOT NULL
    AND l.source_lease_until_ms > CAST(round(unixepoch('subsec') * 1000) AS INTEGER)
GROUP BY b.account_id;
