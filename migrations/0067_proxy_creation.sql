CREATE TABLE proxy_create_receipts (
    key_tag BLOB PRIMARY KEY NOT NULL CHECK(length(key_tag)=32),
    fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
    sealed_response BLOB,
    retry_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    CHECK((sealed_response IS NULL) = (retry_at > 0))
) STRICT, WITHOUT ROWID;
CREATE INDEX proxy_receipt_expiry ON proxy_create_receipts(expires_at);

-- Only counted lists use the last observation. Detail and backups use the original proxy DTO.
CREATE TABLE proxy_latency (
    proxy_id TEXT PRIMARY KEY REFERENCES upstream_proxies(id),
    observation TEXT NOT NULL CHECK(json_valid(observation)),
    timezone TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TRIGGER invalidate_proxy_latency AFTER UPDATE OF identity_tag,deleted_at ON upstream_proxies
WHEN NEW.identity_tag != OLD.identity_tag OR NEW.deleted_at IS NOT OLD.deleted_at
BEGIN
    DELETE FROM proxy_latency WHERE proxy_id=OLD.id;
END;
