-- NULL keeps existing requests on their admitted static pricing.
ALTER TABLE message_calls ADD COLUMN dynamic_rule TEXT CHECK(dynamic_rule IS NULL OR
    (group_id IS NOT NULL AND json_valid(dynamic_rule) AND json_type(dynamic_rule)='object'));
ALTER TABLE message_calls ADD COLUMN final_rate_e4 INTEGER CHECK(final_rate_e4 IS NULL OR
    (state='settled' AND dynamic_rule IS NOT NULL AND final_rate_e4>=0));
CREATE TRIGGER message_call_dynamic_rule_identity BEFORE UPDATE OF dynamic_rule ON message_calls
WHEN NEW.dynamic_rule IS NOT OLD.dynamic_rule
BEGIN SELECT RAISE(ABORT,'receipt dynamic rule changed'); END;
CREATE TRIGGER settled_dynamic_rate_identity BEFORE UPDATE OF final_rate_e4,actual_cost ON message_calls
WHEN OLD.state='settled' AND OLD.dynamic_rule IS NOT NULL AND (NEW.final_rate_e4 IS NOT OLD.final_rate_e4 OR NEW.actual_cost IS NOT OLD.actual_cost)
BEGIN SELECT RAISE(ABORT,'settled price changed'); END;

-- Keep imported reference evidence intact. Once a group has replaced its
-- rule list, its live config is authoritative for dynamic tier references.
ALTER TABLE groups ADD COLUMN dynamic_rules_edited INTEGER NOT NULL DEFAULT 0 CHECK(dynamic_rules_edited IN (0,1));
DROP VIEW level_tier_references;
CREATE VIEW level_tier_references(tier_id,consumer,owner_id) AS
SELECT tier_id,consumer,owner_id FROM legacy_level_tier_refs r
WHERE consumer <> 'dynamic_group' OR NOT EXISTS (
    SELECT 1 FROM groups g WHERE g.id=r.owner_id AND g.dynamic_rules_edited=1)
UNION SELECT m.key,'static_group',g.id FROM groups g,json_each(g.config,'$.level_rate_multipliers') m
 WHERE json_type(g.config,'$.level_rate_multipliers')='object'
UNION SELECT t.value,'dynamic_group',g.id FROM groups g,json_each(g.config,'$.dynamic_rate_rules') d,
 json_each(CASE WHEN d.type='object' THEN d.value ELSE '{}' END,'$.level_tier_ids') t
 WHERE json_type(g.config,'$.dynamic_rate_rules')='array' AND t.type='text'
 AND json_type(CASE WHEN d.type='object' THEN d.value ELSE '{}' END,'$.level_tier_ids')='array';
