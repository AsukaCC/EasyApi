ALTER TABLE panel_settings ADD COLUMN allow_user_view_error_requests INTEGER NOT NULL DEFAULT 0 CHECK(allow_user_view_error_requests IN (0,1));

-- User-visible projection. Never store headers, prompt text or raw provider replies here.
CREATE TABLE user_error_events (
    id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id), key_id TEXT, group_id TEXT,
    created_us INTEGER NOT NULL, phase TEXT NOT NULL, kind TEXT NOT NULL,
    status_code INTEGER NOT NULL, upstream_status_code INTEGER, is_count_tokens INTEGER NOT NULL DEFAULT 0,
    model TEXT NOT NULL, endpoint TEXT NOT NULL, platform TEXT NOT NULL,
    message TEXT NOT NULL, error_body TEXT NOT NULL, stream INTEGER NOT NULL, request_type INTEGER,
    client_ip TEXT, user_agent TEXT
) STRICT;
CREATE INDEX user_errors_time ON user_error_events(user_id,created_us,id);
CREATE INDEX user_errors_key ON user_error_events(user_id,key_id,created_us,id);
