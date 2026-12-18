-- The source keeps multiple event IDs per job. Retain pagination sequence numbers
-- (and the high-water mark used by active deletion previews) across the rebuild.
ALTER TABLE prompt_audit_events RENAME TO previous_prompt_audit_events;
CREATE TABLE prompt_audit_events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT UNIQUE NOT NULL,
    job_id TEXT NOT NULL REFERENCES prompt_audit_jobs(id) ON DELETE CASCADE,
    metadata TEXT NOT NULL CHECK(json_valid(metadata)),
    full_prompt BLOB NOT NULL,
    created_at TEXT NOT NULL
);
INSERT INTO prompt_audit_events(sequence,id,job_id,metadata,full_prompt,created_at)
SELECT sequence,id,job_id,metadata,full_prompt,created_at FROM previous_prompt_audit_events ORDER BY sequence;
INSERT INTO sqlite_sequence(name,seq)
SELECT 'prompt_audit_events',seq FROM sqlite_sequence WHERE name='previous_prompt_audit_events'
    AND NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name='prompt_audit_events');
UPDATE sqlite_sequence SET seq=max(seq,coalesce(
    (SELECT seq FROM sqlite_sequence WHERE name='previous_prompt_audit_events'),0))
WHERE name='prompt_audit_events';
DROP TABLE previous_prompt_audit_events;
CREATE INDEX prompt_audit_events_job ON prompt_audit_events(job_id);
CREATE INDEX prompt_audit_events_page ON prompt_audit_events(created_at DESC,id DESC);
CREATE INDEX prompt_audit_events_group ON prompt_audit_events(json_extract(metadata,'$.snapshot.group_id'),created_at DESC,id DESC);
CREATE INDEX prompt_audit_events_hash ON prompt_audit_events(json_extract(metadata,'$.snapshot.prompt_hash'),created_at DESC,id DESC);

-- Audit trail of the original PostgreSQL scheduling timestamps at cutover.
CREATE TABLE prompt_audit_job_origins (
    job_id TEXT PRIMARY KEY REFERENCES prompt_audit_jobs(id) ON DELETE CASCADE,
    next_attempt TEXT NOT NULL,
    processing_started TEXT,
    processed TEXT,
    updated TEXT NOT NULL,
    last_error_message TEXT NOT NULL
);
ALTER TABLE prompt_audit_payloads ADD COLUMN source_expiry_ms INTEGER;
