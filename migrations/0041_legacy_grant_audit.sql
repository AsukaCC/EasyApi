-- Snapshot observations only: never infer batches or issue a write permit on upgrade.
CREATE TABLE legacy_grant_openings (
    user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id), records INTEGER NOT NULL CHECK(records>=0),
    opening_bonus TEXT NOT NULL, opening_frozen TEXT NOT NULL,
    batch_remaining TEXT NOT NULL, batch_frozen TEXT NOT NULL,
    matches_opening INTEGER NOT NULL CHECK(matches_opening IN (0,1)
        AND matches_opening=(opening_bonus=batch_remaining AND opening_frozen=batch_frozen))
) STRICT;
CREATE TABLE legacy_grant_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0), owners INTEGER NOT NULL CHECK(owners>=0),
    owners_with_difference INTEGER NOT NULL CHECK(owners_with_difference BETWEEN 0 AND owners),
    setting_rows INTEGER NOT NULL CHECK(setting_rows BETWEEN 0 AND 3)
) STRICT;
CREATE INDEX wallet_grant_owner ON wallet_bonus_grants(user_id,id);
