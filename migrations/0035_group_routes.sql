CREATE TABLE composite_model_routes (
    id TEXT PRIMARY KEY NOT NULL, group_id TEXT NOT NULL REFERENCES groups(id),
    public_model TEXT NOT NULL, match_type TEXT NOT NULL DEFAULT 'exact' CHECK(match_type IN ('exact','prefix')),
    target_platform TEXT NOT NULL CHECK(target_platform IN ('anthropic','openai','gemini','antigravity','grok','kimi','zhipu','deepseek','minimax','opencode_go','typesafe')),
    upstream_model TEXT NOT NULL DEFAULT '', endpoint TEXT NOT NULL DEFAULT 'any' CHECK(endpoint IN ('any','messages','count_tokens','responses','chat_completions','embeddings','images','gemini')),
    priority INTEGER NOT NULL DEFAULT 100, enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)), notes TEXT,
    created_at_us INTEGER NOT NULL DEFAULT (unixepoch()*1000000), updated_at_us INTEGER NOT NULL DEFAULT (unixepoch()*1000000), deleted_at INTEGER
) STRICT;
CREATE UNIQUE INDEX composite_route_live ON composite_model_routes(group_id,endpoint,match_type,public_model) WHERE deleted_at IS NULL;
CREATE INDEX composite_route_order ON composite_model_routes(group_id,priority,id) WHERE deleted_at IS NULL;
CREATE TABLE legacy_composite_route_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL, source_rows INTEGER NOT NULL CHECK(source_rows>=0)
) STRICT;
CREATE INDEX grants_by_group ON user_allowed_groups(group_id);
CREATE INDEX subs_by_group ON user_subscriptions(group_id) WHERE deleted_at IS NULL;
