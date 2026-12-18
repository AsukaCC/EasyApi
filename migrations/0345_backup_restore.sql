-- token fences late workers. The staged database carries installed until the new service removes its file.
CREATE TABLE backup_restore (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    record_id TEXT NOT NULL REFERENCES backup_records(id),
    token TEXT NOT NULL,
    phase TEXT NOT NULL CHECK(phase IN ('fetching','ready','installed')),
    failure_envelope BLOB NOT NULL
) STRICT;
