-- Historical events and silences outlive their rule and account.
CREATE TABLE ops_alert_events (
    id TEXT PRIMARY KEY NOT NULL,
    rule_id TEXT,
    severity TEXT NOT NULL,
    status TEXT NOT NULL,
    title TEXT,
    description TEXT,
    metric_value REAL,
    threshold_value REAL,
    dimensions TEXT CHECK(dimensions IS NULL OR json_valid(dimensions)),
    fired_us INTEGER NOT NULL,
    resolved_us INTEGER,
    email_sent INTEGER NOT NULL,
    created_us INTEGER NOT NULL
) STRICT;
CREATE INDEX ops_alert_event_cursor ON ops_alert_events(fired_us DESC,id DESC);
CREATE INDEX ops_alert_event_rule ON ops_alert_events(rule_id,status,fired_us DESC);

CREATE TABLE ops_alert_silences (
    id TEXT PRIMARY KEY NOT NULL,
    rule_id TEXT NOT NULL,
    platform TEXT NOT NULL CHECK(length(platform)<=64),
    group_id TEXT,
    region TEXT CHECK(length(region)<=64),
    until_us INTEGER NOT NULL,
    reason TEXT,
    created_by TEXT,
    created_us INTEGER NOT NULL
) STRICT;
CREATE INDEX ops_alert_silence_lookup ON ops_alert_silences(rule_id,platform,group_id,region,until_us);
