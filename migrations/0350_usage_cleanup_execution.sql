-- Settled native receipts are still required for wallet history and request replay.
CREATE TABLE native_usage_removed (
    id TEXT PRIMARY KEY REFERENCES message_calls(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE VIEW visible_native_usage_history AS
    SELECT m.* FROM native_usage_history m
    WHERE NOT EXISTS(SELECT 1 FROM native_usage_removed d WHERE d.id=m.id);

-- Imported voice and video usage can be the sole evidence that a charge was already booked.
CREATE TABLE removed_usage_charges (
    key_id TEXT NOT NULL,user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL, PRIMARY KEY(key_id,request_id,user_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE dashboard_recomputes (
    id INTEGER PRIMARY KEY, scope TEXT NOT NULL,
    cursor_us INTEGER NOT NULL,end_us INTEGER NOT NULL CHECK(end_us>cursor_us)
) STRICT;
CREATE TABLE dashboard_recompute_epoch (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), generation INTEGER NOT NULL
) STRICT;
INSERT INTO dashboard_recompute_epoch VALUES(1,0);
-- A new task on a restored instance may select a locally remapped account.
CREATE TABLE usage_cleanup_account_filters (
    task_id TEXT PRIMARY KEY REFERENCES usage_cleanup_tasks(id) ON DELETE CASCADE,
    source_account_id TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE native_group_rollup_state (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),closed_before TEXT,retained_us INTEGER,timezone_name TEXT
) STRICT;
INSERT INTO native_group_rollup_state(singleton) VALUES(1);
CREATE TABLE native_group_daily_rollups (
    bucket_date TEXT NOT NULL,group_id TEXT NOT NULL,actual_cost TEXT NOT NULL,PRIMARY KEY(bucket_date,group_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE usage_cleanup_cursors (
    task_id TEXT PRIMARY KEY REFERENCES usage_cleanup_tasks(id) ON DELETE CASCADE,
    measured_us INTEGER NOT NULL, receipt_id TEXT NOT NULL
) STRICT, WITHOUT ROWID;
