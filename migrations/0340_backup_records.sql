-- Keep multipart object names, restore history and operator-visible errors inside the envelope.
CREATE TABLE backup_records (
    id TEXT PRIMARY KEY NOT NULL,
    envelope BLOB NOT NULL
) STRICT;

CREATE TABLE backup_schedule (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    config TEXT NOT NULL CHECK(json_valid(config))
) STRICT;
