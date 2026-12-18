-- Keys are scoped to the consume endpoint; the request fingerprint also binds the owner and subscription.
CREATE TABLE reset_card_replays (
    key_hash TEXT PRIMARY KEY NOT NULL CHECK(length(key_hash)=64),
    fingerprint TEXT NOT NULL CHECK(length(fingerprint)=64), expires_us INTEGER NOT NULL,
    response TEXT CHECK(response IS NULL OR (json_valid(response) AND json_type(response)='object'))
) STRICT, WITHOUT ROWID;
CREATE INDEX reset_replay_expiry ON reset_card_replays(expires_us);
-- A missing response reserves an unresolved legacy key without authorizing another use.
CREATE TABLE legacy_reset_replay_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0), replayable INTEGER NOT NULL CHECK(replayable BETWEEN 0 AND records)
) STRICT;
