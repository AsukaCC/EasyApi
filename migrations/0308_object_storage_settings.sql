-- The paired instance key and purpose authenticate the whole configuration.
CREATE TABLE object_storage_settings (
    purpose TEXT PRIMARY KEY CHECK (purpose IN ('backup_s3_config','image_storage_config')),
    envelope BLOB NOT NULL CHECK (length(envelope) >= 40)
) WITHOUT ROWID;
