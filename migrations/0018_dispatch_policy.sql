-- Only a fresh native installation has known defaults for user/platform quotas,
-- RPM overrides and group routing. Previous candidates did not retain all three.
ALTER TABLE installation ADD COLUMN native_dispatch INTEGER NOT NULL DEFAULT 0 CHECK(native_dispatch IN (0,1));
CREATE INDEX upstream_groups_by_group ON upstream_account_groups(group_id,account_id);
CREATE TABLE gateway_rpm (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    scope TEXT NOT NULL, minute INTEGER NOT NULL, requests INTEGER NOT NULL CHECK(requests>0),
    PRIMARY KEY(user_id,scope)
) STRICT, WITHOUT ROWID;
