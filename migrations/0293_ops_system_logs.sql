CREATE TABLE ops_system_logs (
    id TEXT PRIMARY KEY NOT NULL,
    created_us INTEGER NOT NULL,
    host TEXT,
    level TEXT NOT NULL COLLATE NOCASE,
    component TEXT NOT NULL,
    message TEXT NOT NULL,
    request_id TEXT,
    client_request_id TEXT,
    user_id TEXT,
    api_key_id TEXT,
    account_id TEXT,
    platform TEXT,
    model TEXT,
    extra TEXT NOT NULL CHECK(json_valid(extra))
) STRICT;
CREATE INDEX ops_log_time ON ops_system_logs(created_us DESC,id DESC);
CREATE INDEX ops_log_host ON ops_system_logs(host,created_us DESC);
CREATE INDEX ops_log_level ON ops_system_logs(level,created_us DESC);
CREATE INDEX ops_log_component ON ops_system_logs(component,created_us DESC);
CREATE INDEX ops_log_request ON ops_system_logs(request_id) WHERE request_id IS NOT NULL;
CREATE INDEX ops_log_client_request ON ops_system_logs(client_request_id) WHERE client_request_id IS NOT NULL;
CREATE INDEX ops_log_user ON ops_system_logs(user_id,created_us DESC) WHERE user_id IS NOT NULL;
CREATE INDEX ops_log_key ON ops_system_logs(api_key_id,created_us DESC) WHERE api_key_id IS NOT NULL;
CREATE INDEX ops_log_account ON ops_system_logs(account_id,created_us DESC) WHERE account_id IS NOT NULL;
CREATE INDEX ops_log_platform_model ON ops_system_logs(platform,model,created_us DESC);
CREATE TABLE ops_system_log_cleanup_audits (
    id TEXT PRIMARY KEY NOT NULL,
    created_us INTEGER NOT NULL,
    operator_id TEXT NOT NULL,
    conditions TEXT NOT NULL CHECK(json_valid(conditions)),
    deleted_rows INTEGER NOT NULL CHECK(deleted_rows>=0)
) STRICT;
CREATE INDEX ops_log_cleanup_time ON ops_system_log_cleanup_audits(created_us DESC,id DESC);
CREATE TABLE ops_system_log_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL
) STRICT;
