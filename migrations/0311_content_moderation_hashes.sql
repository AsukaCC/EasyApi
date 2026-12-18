-- Same normalized SHA-256 identifiers as the upstream flagged-input set.
CREATE TABLE content_moderation_hashes (
    input_hash TEXT PRIMARY KEY CHECK(length(input_hash)=64 AND input_hash NOT GLOB '*[^0-9a-f]*')
) STRICT, WITHOUT ROWID;
CREATE INDEX moderation_log_retention ON content_moderation_logs(flagged,created_us);
