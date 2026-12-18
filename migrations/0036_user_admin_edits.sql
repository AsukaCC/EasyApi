-- Only new operator actions. Never infer past adjustments from current limits.
CREATE TABLE user_admin_edit_events (
    id INTEGER PRIMARY KEY, actor_id TEXT NOT NULL, user_id TEXT NOT NULL,
    changed_at TEXT NOT NULL, old_role TEXT NOT NULL, new_role TEXT NOT NULL,
    concurrency_delta INTEGER NOT NULL,
    adjustment_code TEXT UNIQUE CHECK(adjustment_code IS NULL OR length(adjustment_code)=32),
    CHECK(old_role<>new_role OR concurrency_delta<>0),
    CHECK((concurrency_delta=0)=(adjustment_code IS NULL))
) STRICT;
CREATE INDEX user_admin_edit_history ON user_admin_edit_events(user_id,id);
