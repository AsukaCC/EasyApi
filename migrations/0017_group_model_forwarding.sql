-- NULL is unknown on older projections, not an empty mapping.
ALTER TABLE groups ADD COLUMN model_forwarding TEXT
    CHECK(model_forwarding IS NULL OR (json_valid(model_forwarding) AND json_type(model_forwarding)='object'));
UPDATE groups SET model_forwarding='{}'
WHERE id='00000000-0000-7000-8000-000000000001' AND config='{}';
