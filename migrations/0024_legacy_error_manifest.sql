-- Presence certifies a checked full snapshot, including a legitimately empty one.
-- An in-place upgrade alone must never enable legacy error history.
CREATE TABLE legacy_error_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    source_rows INTEGER NOT NULL, unowned INTEGER NOT NULL, owned INTEGER NOT NULL,
    listed INTEGER NOT NULL, count_tokens INTEGER NOT NULL, recovered INTEGER NOT NULL,
    owners INTEGER NOT NULL, first_us INTEGER, last_us INTEGER,
    CHECK(source_rows=unowned+owned AND owned=listed+count_tokens+recovered),
    CHECK(min(unowned,listed,count_tokens,recovered,owners)>=0)
) STRICT;
