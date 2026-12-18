CREATE TABLE opencode_usage_schedule (
    account_id TEXT PRIMARY KEY REFERENCES upstream_account_data(account_id) ON DELETE CASCADE,
    dirty INTEGER NOT NULL DEFAULT 1 CHECK (dirty IN (0,1)),
    observed_us INTEGER,
    not_before_us INTEGER
) STRICT, WITHOUT ROWID;
CREATE INDEX opencode_usage_pending ON opencode_usage_schedule(account_id) WHERE dirty=1;
INSERT INTO opencode_usage_schedule(account_id)
    SELECT account_id FROM upstream_account_data WHERE opencode_usage_group<>'';

CREATE TRIGGER opencode_usage_insert AFTER INSERT ON upstream_account_data
WHEN NEW.opencode_usage_group<>''
BEGIN
    INSERT INTO opencode_usage_schedule(account_id) VALUES(NEW.account_id);
END;
CREATE TRIGGER opencode_usage_change AFTER UPDATE OF envelope,opencode_usage_group ON upstream_account_data
WHEN NEW.opencode_usage_group<>''
BEGIN
    INSERT INTO opencode_usage_schedule(account_id) VALUES(NEW.account_id)
    ON CONFLICT(account_id) DO UPDATE SET dirty=1;
END;
CREATE TRIGGER opencode_usage_leave AFTER UPDATE OF opencode_usage_group ON upstream_account_data
WHEN OLD.opencode_usage_group<>'' AND coalesce(NEW.opencode_usage_group,'')=''
BEGIN
    DELETE FROM opencode_usage_schedule WHERE account_id=NEW.account_id;
END;

CREATE TABLE opencode_usage_leader (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    owner TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
