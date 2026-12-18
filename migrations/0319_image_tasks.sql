CREATE TABLE image_tasks (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    key_id TEXT NOT NULL,
    platform TEXT NOT NULL,
    endpoint TEXT NOT NULL CHECK(endpoint IN ('generations','edits')),
    content_type TEXT NOT NULL,
    peer TEXT,
    payload_key TEXT NOT NULL,
    detached INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'queued' CHECK(status IN ('queued','processing','completed','failed','canceled')),
    generation INTEGER NOT NULL DEFAULT 0,
    attempt INTEGER NOT NULL DEFAULT 0,
    due INTEGER NOT NULL DEFAULT 0,
    lease TEXT,
    http_status INTEGER,
    response BLOB,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    completed_at INTEGER,
    expires_at INTEGER NOT NULL DEFAULT (unixepoch()+86400)
);
CREATE INDEX image_tasks_due ON image_tasks(status,due);
CREATE INDEX image_tasks_expiry ON image_tasks(expires_at);
