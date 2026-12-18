CREATE TABLE announcements (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    content TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft',
    notify_mode TEXT NOT NULL DEFAULT 'silent',
    targeting TEXT CHECK (targeting IS NULL OR json_type(targeting) = 'object'),
    starts_at_us INTEGER,
    ends_at_us INTEGER,
    created_by TEXT,
    updated_by TEXT,
    created_at_us INTEGER NOT NULL,
    updated_at_us INTEGER NOT NULL
);
CREATE INDEX announcements_status_id ON announcements(status, id DESC);
