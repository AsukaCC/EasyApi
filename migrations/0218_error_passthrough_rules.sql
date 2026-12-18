CREATE TABLE error_passthrough_rules (
    id TEXT PRIMARY KEY,
    config TEXT NOT NULL CHECK(json_valid(config)),
    priority INTEGER GENERATED ALWAYS AS (json_extract(config,'$.priority')) STORED NOT NULL,
    enabled INTEGER GENERATED ALWAYS AS (json_extract(config,'$.enabled')) STORED NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;
CREATE INDEX error_passthrough_rules_order ON error_passthrough_rules(priority,id);
CREATE INDEX error_passthrough_active ON error_passthrough_rules(priority,id) WHERE enabled=1;
