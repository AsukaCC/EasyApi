CREATE TABLE gemini_quota_settings (
    name TEXT PRIMARY KEY CHECK(name='gemini_quota_policy'),
    value TEXT NOT NULL
) STRICT;
