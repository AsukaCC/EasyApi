CREATE TABLE ollama_usage_schedule (
    account_id TEXT PRIMARY KEY REFERENCES upstream_account_data(account_id) ON DELETE CASCADE,
    dirty INTEGER NOT NULL DEFAULT 1 CHECK (dirty IN (0,1)),
    observed_us INTEGER,
    not_before_us INTEGER
) STRICT, WITHOUT ROWID;
CREATE INDEX ollama_usage_pending ON ollama_usage_schedule(account_id) WHERE dirty=1;
INSERT INTO ollama_usage_schedule(account_id)
    SELECT account_id FROM upstream_account_data WHERE ollama_usage_group<>'';

CREATE TRIGGER ollama_usage_insert AFTER INSERT ON upstream_account_data
WHEN NEW.ollama_usage_group<>''
BEGIN
    INSERT INTO ollama_usage_schedule(account_id) VALUES(NEW.account_id);
END;
CREATE TRIGGER ollama_usage_change AFTER UPDATE OF envelope,ollama_usage_group ON upstream_account_data
WHEN NEW.ollama_usage_group<>''
BEGIN
    INSERT INTO ollama_usage_schedule(account_id) VALUES(NEW.account_id)
    ON CONFLICT(account_id) DO UPDATE SET dirty=1;
END;
CREATE TRIGGER ollama_usage_leave AFTER UPDATE OF ollama_usage_group ON upstream_account_data
WHEN OLD.ollama_usage_group<>'' AND coalesce(NEW.ollama_usage_group,'')=''
BEGIN
    DELETE FROM ollama_usage_schedule WHERE account_id=NEW.account_id;
END;

CREATE TABLE ollama_usage_leader (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    owner TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
