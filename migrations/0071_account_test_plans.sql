-- Deleting an account retires its test plans and execution results while the
-- account identity itself remains available to usage and billing history.
CREATE TABLE scheduled_test_plans (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    model_id TEXT NOT NULL DEFAULT '',
    cron_expression TEXT NOT NULL DEFAULT '*/30 * * * *',
    enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
    max_results INTEGER NOT NULL DEFAULT 50,
    auto_recover INTEGER NOT NULL DEFAULT 0 CHECK(auto_recover IN (0,1)),
    last_run_at TEXT, next_run_at TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
CREATE INDEX scheduled_test_by_account ON scheduled_test_plans(account_id,created_at DESC);
CREATE INDEX scheduled_test_due ON scheduled_test_plans(next_run_at) WHERE enabled=1;

CREATE TABLE scheduled_test_results (
    id TEXT PRIMARY KEY NOT NULL,
    plan_id TEXT NOT NULL REFERENCES scheduled_test_plans(id) ON DELETE CASCADE,
    status TEXT NOT NULL DEFAULT 'success',
    response_text TEXT NOT NULL DEFAULT '',
    error_message TEXT NOT NULL DEFAULT '',
    latency_ms INTEGER NOT NULL DEFAULT 0,
    started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    finished_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
CREATE INDEX scheduled_test_results_by_plan ON scheduled_test_results(plan_id,created_at DESC);
