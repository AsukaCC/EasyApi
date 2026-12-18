-- The account ZIP has no plan IDs. Only its explicit source binding may
-- attach staged PostgreSQL history to a live account.
ALTER TABLE scheduled_test_results ADD COLUMN legacy_output BLOB;
CREATE TABLE legacy_scheduled_test_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL,
    plans INTEGER NOT NULL,
    results INTEGER NOT NULL
) STRICT;

CREATE TABLE pending_scheduled_test_plans (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL REFERENCES legacy_account_creation_times(account_id),
    model_id TEXT NOT NULL,
    cron_expression TEXT NOT NULL,
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    auto_recover INTEGER NOT NULL CHECK(auto_recover IN (0,1)),
    max_results INTEGER NOT NULL,
    last_run_at TEXT,
    next_run_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;
CREATE INDEX pending_scheduled_test_by_account ON pending_scheduled_test_plans(account_id);
CREATE TABLE pending_scheduled_test_results (
    id TEXT PRIMARY KEY NOT NULL,
    plan_id TEXT NOT NULL REFERENCES pending_scheduled_test_plans(id) ON DELETE CASCADE,
    status TEXT NOT NULL,
    legacy_output BLOB NOT NULL,
    latency_ms INTEGER NOT NULL,
    started_at TEXT NOT NULL,
    finished_at TEXT NOT NULL,
    created_at TEXT NOT NULL
) STRICT;
CREATE INDEX pending_scheduled_test_by_plan ON pending_scheduled_test_results(plan_id);
