-- Keep source counts and authenticated envelopes available for migration reconciliation.
CREATE TABLE passkey_management (
    kind TEXT NOT NULL DEFAULT 'credential' CHECK(kind='credential'),
    id TEXT PRIMARY KEY,
    name TEXT,
    revoked INTEGER NOT NULL CHECK(revoked IN (0,1)),
    FOREIGN KEY(kind,id) REFERENCES legacy_passkey_archive(kind,id) ON DELETE CASCADE,
    CHECK((revoked=1 AND name IS NULL) OR (revoked=0 AND length(name) BETWEEN 1 AND 100))
) STRICT;

ALTER TABLE panel_settings ADD COLUMN passkey_enabled INTEGER CHECK(passkey_enabled IN (0,1));
