CREATE TABLE billing_probe_settings (
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    enabled INTEGER NOT NULL CHECK(enabled IN (0, 1)),
    interval_minutes INTEGER NOT NULL CHECK(interval_minutes BETWEEN 5 AND 1440)
) STRICT;
INSERT INTO billing_probe_settings(singleton, enabled, interval_minutes) VALUES(1, 1, 30);
