CREATE TABLE legacy_scoped_admin_receipts (
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64),
    expires_us INTEGER NOT NULL,
    extend_response TEXT CHECK(extend_response IS NULL OR json_valid(extend_response)),
    PRIMARY KEY(scope,key_hash)
) STRICT, WITHOUT ROWID;

ALTER TABLE legacy_admin_extend_manifest ADD COLUMN scoped_records INTEGER CHECK(scoped_records>=0);
ALTER TABLE legacy_admin_extend_manifest ADD COLUMN scoped_replayable INTEGER CHECK(scoped_replayable BETWEEN 0 AND scoped_records);
