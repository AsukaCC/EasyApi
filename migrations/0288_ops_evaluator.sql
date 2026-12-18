CREATE TABLE ops_evaluator_leases (
    name TEXT PRIMARY KEY NOT NULL,
    owner TEXT NOT NULL,
    expires_us INTEGER NOT NULL
) STRICT;
CREATE TABLE ops_job_heartbeats (
    job_name TEXT PRIMARY KEY NOT NULL,
    last_run_us INTEGER,
    last_success_us INTEGER,
    last_error_us INTEGER,
    last_error TEXT,
    last_duration_ms INTEGER,
    last_result TEXT,
    updated_us INTEGER NOT NULL
) STRICT;
CREATE INDEX ops_alert_latest_event ON ops_alert_events(rule_id,fired_us DESC,id DESC);
