-- A verified legacy snapshot is read-only history, never a dispatch receipt.
CREATE TABLE legacy_usage_history (
    id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id), key_id TEXT,
    group_id TEXT, measured_us INTEGER NOT NULL, raw_model TEXT NOT NULL, original_requested_model TEXT,
    upstream_model TEXT, raw_kind INTEGER NOT NULL, raw_stream INTEGER NOT NULL, hide_old_test INTEGER NOT NULL,
    doc TEXT NOT NULL CHECK(json_valid(doc)),
    requested_model TEXT GENERATED ALWAYS AS (coalesce(nullif(trim(original_requested_model),''),raw_model)) VIRTUAL,
    kind TEXT GENERATED ALWAYS AS (doc->>'request_type') VIRTUAL,
    compaction INTEGER GENERATED ALWAYS AS (doc->>'native_compaction_v2') VIRTUAL,
    billing_type INTEGER GENERATED ALWAYS AS (doc->>'billing_type') VIRTUAL,
    mode TEXT GENERATED ALWAYS AS (coalesce(nullif(doc->>'billing_mode',''),iif(doc->>'image_count'>0,'image','token'))) VIRTUAL,
    input_tokens INTEGER GENERATED ALWAYS AS (doc->>'input_tokens') VIRTUAL,
    output_tokens INTEGER GENERATED ALWAYS AS (doc->>'output_tokens') VIRTUAL,
    cache_create INTEGER GENERATED ALWAYS AS (doc->>'cache_creation_tokens') VIRTUAL,
    cache_read INTEGER GENERATED ALWAYS AS (doc->>'cache_read_tokens') VIRTUAL,
    -- -> preserves the JSON numeric spelling; ->> would pass money through REAL.
    base_cost TEXT GENERATED ALWAYS AS (doc->'total_cost') VIRTUAL,
    actual_cost TEXT GENERATED ALWAYS AS (doc->'actual_cost') VIRTUAL,
    duration_ms INTEGER GENERATED ALWAYS AS (doc->>'duration_ms') VIRTUAL,
    endpoint TEXT GENERATED ALWAYS AS (coalesce(nullif(trim(doc->>'inbound_endpoint'),''),'unknown')) VIRTUAL
) STRICT;
CREATE INDEX legacy_history_time ON legacy_usage_history(user_id,measured_us,id);
CREATE INDEX legacy_history_model ON legacy_usage_history(user_id,requested_model,measured_us,id);
CREATE INDEX legacy_history_key ON legacy_usage_history(user_id,key_id,measured_us,id);
CREATE TABLE legacy_usage_manifest (singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL, records INTEGER NOT NULL CHECK(records>=0), first_us INTEGER, last_us INTEGER, tokens TEXT NOT NULL, base_e10 TEXT NOT NULL, paid_e10 TEXT NOT NULL) STRICT;
CREATE VIEW native_usage_history AS SELECT m.*, 'sync' AS kind,1 AS raw_kind,0 AS raw_stream,0 AS compaction,0 AS billing_type,'token' AS mode,0 AS cache_create,0 AS cache_read,'/v1/messages' AS endpoint FROM message_calls m WHERE state='settled';
