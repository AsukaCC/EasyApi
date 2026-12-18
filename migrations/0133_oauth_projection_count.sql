ALTER TABLE legacy_email_identity_manifest
    ADD COLUMN oauth_source_rows INTEGER CHECK(oauth_source_rows>=0);
