-- The legacy single-group updater can change the primary without replacing group_ids.
ALTER TABLE personal_keys ADD COLUMN ordered_groups TEXT
    CHECK (ordered_groups IS NULL OR json_type(ordered_groups) = 'array');
UPDATE personal_keys SET ordered_groups=json_array(group_id) WHERE group_id IS NOT NULL;
