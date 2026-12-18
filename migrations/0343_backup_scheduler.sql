-- A successful reservation consumes the cron minute even if the subsequent upload fails.
CREATE TABLE backup_schedule_runtime (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    last_minute INTEGER,
    archive_checkpoint TEXT
) STRICT;
