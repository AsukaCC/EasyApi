ALTER TABLE gemini_oauth_sessions ADD COLUMN attempt_id TEXT;
ALTER TABLE gemini_oauth_sessions ADD COLUMN retry_after INTEGER NOT NULL DEFAULT 0;
