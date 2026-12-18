CREATE TABLE password_reset_deliveries (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    sent_at INTEGER NOT NULL
) STRICT;
