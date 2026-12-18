-- Keep unknown historical times NULL on an existing SQLite database.
ALTER TABLE user_level_rules ADD COLUMN created_at TEXT;
ALTER TABLE user_level_rules ADD COLUMN updated_at TEXT;
ALTER TABLE user_level_tiers ADD COLUMN created_at TEXT;
ALTER TABLE user_level_tiers ADD COLUMN updated_at TEXT;
CREATE INDEX level_rule_members ON user_level_assignments(rule_id,user_id);

-- Read-only dependencies of legacy consumers not yet managed by SQLite.
CREATE TABLE legacy_level_tier_refs (
    tier_id TEXT NOT NULL, consumer TEXT NOT NULL CHECK(consumer IN ('announcement','dynamic_group')),
    owner_id TEXT NOT NULL, PRIMARY KEY(tier_id,consumer,owner_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE legacy_level_ref_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    source_rows INTEGER NOT NULL CHECK(source_rows>=0)
) STRICT;

-- Each consumer counts once per tier, even if it repeats a dynamic condition
-- or exists in both the live group JSON and the imported source projection.
CREATE VIEW level_tier_references(tier_id,consumer,owner_id) AS
SELECT tier_id,consumer,owner_id FROM legacy_level_tier_refs
UNION SELECT m.key,'static_group',g.id FROM groups g,json_each(g.config,'$.level_rate_multipliers') m
 WHERE json_type(g.config,'$.level_rate_multipliers')='object'
UNION SELECT t.value,'dynamic_group',g.id FROM groups g,json_each(g.config,'$.dynamic_rate_rules') d,
 json_each(CASE WHEN d.type='object' THEN d.value ELSE '{}' END,'$.level_tier_ids') t
 WHERE json_type(g.config,'$.dynamic_rate_rules')='array' AND t.type='text'
 AND json_type(CASE WHEN d.type='object' THEN d.value ELSE '{}' END,'$.level_tier_ids')='array';
