-- Offline staging only. No login, setup, wallet or role lookup reads this table.
CREATE TABLE legacy_user_stage (
    source_id TEXT NOT NULL,
    user_id TEXT PRIMARY KEY NOT NULL,
    active_email_tag BLOB UNIQUE CHECK(active_email_tag IS NULL OR length(active_email_tag)=32),
    digest BLOB NOT NULL CHECK(length(digest)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT;
CREATE INDEX legacy_users_by_source ON legacy_user_stage(source_id,user_id);
