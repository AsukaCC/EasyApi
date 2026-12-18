CREATE TABLE prompt_audit_jobs (
    id TEXT PRIMARY KEY NOT NULL,
    mode TEXT NOT NULL,
    status TEXT NOT NULL,
    config_version INTEGER NOT NULL,
    max_attempts INTEGER NOT NULL,
    snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
    created_at TEXT NOT NULL
);
CREATE INDEX prompt_audit_jobs_status_time ON prompt_audit_jobs(status,created_at);

CREATE TABLE prompt_audit_events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT UNIQUE NOT NULL,
    job_id TEXT NOT NULL UNIQUE REFERENCES prompt_audit_jobs(id),
    metadata TEXT NOT NULL CHECK(json_valid(metadata)),
    full_prompt BLOB NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX prompt_audit_events_page ON prompt_audit_events(created_at DESC,id DESC);
CREATE INDEX prompt_audit_events_group ON prompt_audit_events(json_extract(metadata,'$.snapshot.group_id'),created_at DESC,id DESC);
CREATE INDEX prompt_audit_events_hash ON prompt_audit_events(json_extract(metadata,'$.snapshot.prompt_hash'),created_at DESC,id DESC);
