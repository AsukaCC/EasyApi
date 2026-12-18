-- Capture the two independently assigned account IDs when an operator creates
-- a task. A NULL ID never selects a receipt from that namespace.
CREATE TABLE usage_cleanup_account_scope (
    task_id TEXT PRIMARY KEY REFERENCES usage_cleanup_tasks(id) ON DELETE CASCADE,
    local_id TEXT, archive_id TEXT,
    CHECK(local_id IS NOT NULL OR archive_id IS NOT NULL)
) STRICT, WITHOUT ROWID;
INSERT INTO usage_cleanup_account_scope(task_id,local_id,archive_id)
SELECT t.id,t.filters->>'account_id',f.source_account_id
FROM usage_cleanup_account_filters f JOIN usage_cleanup_tasks t ON t.id=f.task_id;
