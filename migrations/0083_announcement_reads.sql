CREATE TABLE announcement_reads (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    announcement_id TEXT NOT NULL REFERENCES announcements(id) ON DELETE CASCADE,
    read_at_us INTEGER NOT NULL,
    PRIMARY KEY (user_id, announcement_id)
);
CREATE INDEX announcement_reads_by_announcement ON announcement_reads(announcement_id);
