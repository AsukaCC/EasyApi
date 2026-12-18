-- Metadata only: installing this migration does not grant access or change billing.
CREATE TABLE user_group_overrides (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    rate_units INTEGER CHECK(rate_units BETWEEN 0 AND 9999999999),
    rpm_override INTEGER CHECK(rpm_override BETWEEN 0 AND 2147483647),
    PRIMARY KEY(user_id,group_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE legacy_group_override_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    source_rows INTEGER NOT NULL CHECK(source_rows>=0)
) STRICT;
