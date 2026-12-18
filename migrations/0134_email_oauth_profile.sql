ALTER TABLE email_oauth_identities ADD COLUMN metadata TEXT NOT NULL DEFAULT '{}'
    CHECK(json_valid(metadata) AND json_type(metadata)='object');
