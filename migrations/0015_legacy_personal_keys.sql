-- Offline records never authorize traffic. Deleted keys keep history, not reusable credentials.
CREATE TABLE legacy_personal_key_stage (
    key_id TEXT PRIMARY KEY NOT NULL,
    source_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    group_id TEXT,
    lookup BLOB UNIQUE CHECK (lookup IS NULL OR length(lookup)=32),
    envelope BLOB NOT NULL CHECK (length(envelope)>40),
    FOREIGN KEY (source_id,user_id) REFERENCES legacy_user_stage(source_id,user_id),
    FOREIGN KEY (source_id,group_id) REFERENCES legacy_group_stage(source_id,group_id)
) STRICT;
CREATE INDEX legacy_keys_by_source ON legacy_personal_key_stage(source_id,key_id);
ALTER TABLE personal_keys ADD COLUMN last_used_at TEXT;
