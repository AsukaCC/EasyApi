CREATE TABLE audit_logs (
    id TEXT PRIMARY KEY,
    created_us INTEGER NOT NULL,
    actor_user_id TEXT,
    actor_email TEXT NOT NULL DEFAULT '',
    actor_role TEXT NOT NULL DEFAULT '',
    auth_method TEXT NOT NULL DEFAULT '',
    credential_masked TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL DEFAULT '',
    method TEXT NOT NULL DEFAULT '',
    path TEXT NOT NULL DEFAULT '',
    request_id TEXT NOT NULL DEFAULT '',
    client_ip TEXT NOT NULL DEFAULT '',
    user_agent TEXT NOT NULL DEFAULT '',
    request_body TEXT NOT NULL DEFAULT '',
    status_code INTEGER NOT NULL DEFAULT 0,
    latency_ms INTEGER NOT NULL DEFAULT 0,
    extra TEXT NOT NULL DEFAULT '{}'
) STRICT;
CREATE INDEX audit_logs_time ON audit_logs(created_us DESC,id DESC);
CREATE INDEX audit_logs_actor_time ON audit_logs(actor_user_id,created_us DESC);
CREATE INDEX audit_logs_ip ON audit_logs(client_ip);
