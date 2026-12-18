ALTER TABLE totp_logins ADD COLUMN oauth_context TEXT
    CHECK(oauth_context IS NULL OR (json_valid(oauth_context) AND json_type(oauth_context)='object'));
