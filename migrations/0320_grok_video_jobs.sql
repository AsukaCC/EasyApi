-- A create holds only an in-flight estimate. Accepting a job releases it.
-- The upstream handle is indexed with a keyed digest and never used as a URL.
CREATE TABLE grok_video_jobs (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL, key_id TEXT NOT NULL, group_id TEXT NOT NULL, account_id TEXT NOT NULL,
    subscription_id TEXT,
    request_tag BLOB NOT NULL, payload_tag BLOB NOT NULL, explicit_id INTEGER NOT NULL,
    task_tag BLOB,
    hold_until INTEGER NOT NULL DEFAULT (unixepoch()+120),
    model TEXT NOT NULL, billing_model TEXT NOT NULL, upstream_model TEXT NOT NULL,
    resolution TEXT NOT NULL CHECK(resolution IN ('480p','720p','1080p')),
    seconds INTEGER NOT NULL CHECK(seconds BETWEEN 1 AND 15),
    estimate TEXT NOT NULL, created_us INTEGER NOT NULL, expires_at INTEGER NOT NULL,
    UNIQUE(key_id,request_tag), UNIQUE(user_id,key_id,group_id,task_tag)
) STRICT;
CREATE INDEX grok_video_jobs_expiry ON grok_video_jobs(expires_at);
CREATE INDEX grok_video_jobs_payload ON grok_video_jobs(key_id,payload_tag) WHERE task_tag IS NULL;
DROP VIEW native_dispatch_occupancy;
CREATE VIEW native_dispatch_occupancy AS
    SELECT id,user_id,account_id,subscription_id FROM message_calls
    WHERE state<>'settled' AND (subscription_id IS NULL OR state='sending')
    UNION ALL
    SELECT id,user_id,account_id,subscription_id FROM grok_video_jobs
    WHERE task_tag IS NULL AND hold_until>unixepoch();
