CREATE TABLE user_attribute_definitions (
    id TEXT PRIMARY KEY NOT NULL, key TEXT NOT NULL, name TEXT NOT NULL, type TEXT NOT NULL,
    description TEXT, options TEXT CHECK(options IS NULL OR json_valid(options)),
    required INTEGER NOT NULL DEFAULT 0 CHECK(required IN (0,1)),
    validation TEXT CHECK(validation IS NULL OR json_valid(validation)), placeholder TEXT,
    display_order INTEGER NOT NULL DEFAULT 0, enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
    created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL, deleted_us INTEGER
) STRICT;
CREATE UNIQUE INDEX attribute_live_key ON user_attribute_definitions(key) WHERE deleted_us IS NULL;
CREATE TABLE user_attribute_values (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    attribute_id TEXT NOT NULL REFERENCES user_attribute_definitions(id) ON DELETE CASCADE,
    value TEXT, created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL, UNIQUE(user_id,attribute_id)
) STRICT;
CREATE INDEX attribute_owners ON user_attribute_values(attribute_id,user_id);
-- Upgrading a candidate cannot establish that its unimported attribute tables were empty.
CREATE TABLE legacy_attribute_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    definitions INTEGER NOT NULL CHECK(definitions>=0), value_rows INTEGER NOT NULL CHECK(value_rows>=0)
) STRICT;
