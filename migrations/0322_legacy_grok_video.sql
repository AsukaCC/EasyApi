-- The three Redis namespaces expire independently. A binding names an old
-- account ID, which is resolved only through its verified import origin.
CREATE TABLE legacy_grok_video_cache (
    tag BLOB PRIMARY KEY NOT NULL CHECK(length(tag)=32),
    kind TEXT NOT NULL CHECK(kind IN ('binding','pending','claim')),
    source_id TEXT NOT NULL,
    value TEXT NOT NULL,
    expires_ms INTEGER NOT NULL,
    key_id TEXT, charge_tag BLOB,
    CHECK((kind='claim' AND value='1' AND key_id IS NOT NULL AND length(charge_tag) IS 32)
       OR (kind<>'claim' AND key_id IS NULL AND charge_tag IS NULL)),
    CHECK(kind<>'pending' OR json_valid(value))
) STRICT;
CREATE INDEX legacy_grok_video_expiry ON legacy_grok_video_cache(expires_ms);
CREATE TABLE legacy_grok_video_debits (
    key_id TEXT NOT NULL, charge_tag BLOB NOT NULL CHECK(length(charge_tag)=32),
    PRIMARY KEY(key_id,charge_tag)
) STRICT, WITHOUT ROWID;
