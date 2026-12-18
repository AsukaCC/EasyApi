-- An opening snapshot, not live counters. Existing databases remain uncertified.
CREATE TABLE legacy_pending_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL, pending INTEGER NOT NULL CHECK(pending>=0),
    activated INTEGER NOT NULL CHECK(activated>=0), cancelled INTEGER NOT NULL CHECK(cancelled>=0),
    reset_card_count INTEGER NOT NULL CHECK(reset_card_count>=0),
    CHECK(records=pending+activated+cancelled)
) STRICT;
