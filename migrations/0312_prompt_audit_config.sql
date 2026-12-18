CREATE TABLE prompt_audit_config (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    config TEXT NOT NULL CHECK(json_valid(config))
) STRICT;
