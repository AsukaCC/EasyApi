ALTER TABLE panel_settings ADD COLUMN risk_control_enabled INTEGER NOT NULL DEFAULT 0 CHECK(risk_control_enabled IN (0,1));

CREATE TABLE content_moderation_config (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    envelope BLOB NOT NULL CHECK(length(envelope)>=40)
);

CREATE TABLE content_moderation_logs (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT,
    group_id TEXT,
    endpoint TEXT NOT NULL,
    action TEXT NOT NULL,
    flagged INTEGER NOT NULL CHECK(flagged IN (0,1)),
    auto_banned INTEGER NOT NULL CHECK(auto_banned IN (0,1)),
    created_us INTEGER NOT NULL,
    detail TEXT NOT NULL CHECK(json_valid(detail))
) STRICT;
CREATE INDEX moderation_log_user_time ON content_moderation_logs(user_id,created_us);
CREATE INDEX moderation_log_time ON content_moderation_logs(created_us DESC,id DESC);
