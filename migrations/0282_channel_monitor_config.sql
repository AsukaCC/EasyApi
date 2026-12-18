CREATE TABLE channel_monitor_settings (
    name TEXT PRIMARY KEY CHECK(name IN (
        'channel_monitor_enabled','channel_monitor_user_visible','channel_monitor_mode',
        'channel_monitor_default_interval_seconds','channel_monitor_hide_throughput',
        'channel_monitor_show_quota','channel_monitor_hide_user_ranking'
    )),
    value TEXT NOT NULL
) STRICT;

CREATE TABLE channel_monitor_config (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    version INTEGER NOT NULL,
    source_enabled INTEGER NOT NULL CHECK(source_enabled IN (0,1)),
    document TEXT NOT NULL CHECK(json_valid(document) AND json_type(document)='object'),
    updated_at TEXT NOT NULL,
    updated_by TEXT,
    pristine INTEGER NOT NULL CHECK(pristine IN (0,1))
) STRICT;

-- Factory state after fixed upstream migrations 194 through 274. Migration 197
-- advanced version before the version-1 interval and cache threshold updates.
INSERT INTO channel_monitor_config VALUES(1,5,1,'{"refresh_interval_seconds":60,"platforms":[{"platform":"anthropic","enabled":true,"models":["claude-opus-5","claude-opus-4-8","claude-opus-4-7","claude-opus-4-6","claude-opus-4.6","claude-opus-4-5","claude-opus-4-1","claude-opus-4","claude-fable-5","claude-sonnet-5","claude-sonnet-4-6","claude-sonnet-4.6","claude-sonnet-4-5","claude-sonnet-4.5","claude-sonnet-4","claude-haiku-4-5","claude-haiku-4.5","claude-3-7-sonnet","claude-3-5-sonnet","claude-3-5-haiku"]},{"platform":"openai","enabled":true,"models":["gpt-5.6-sol","gpt-5.6-terra","gpt-5.6-luna","gpt-5.6","gpt-5.5","gpt-5.4","gpt-5.4-mini","gpt-5.3-codex-spark","gpt-5.2","gpt-5.2-pro","gpt-5","gpt-4.1","gpt-4.1-mini","gpt-4.1-nano","gpt-4o","gpt-4o-mini","gpt-4-turbo","gpt-4","o3","o3-mini","o4-mini","codex-auto-review","gpt-image-2","gpt-image-1"]},{"platform":"grok","enabled":true,"models":["grok-4.5","grok-4.5-latest","grok-4.3","grok-4.20-multi-agent","grok-4.20-0309-reasoning","grok-4.20-0309-non-reasoning","grok-build-0.1","grok-build","grok-3-mini","grok-3-mini-fast","grok-code-fast-1","grok-code-fast"]},{"platform":"kimi","enabled":true,"models":[]},{"platform":"zhipu","enabled":true,"models":[]},{"platform":"deepseek","enabled":true,"models":[]},{"platform":"minimax","enabled":true,"models":[]},{"platform":"opencode_go","enabled":false,"models":[]}],"group_ids":[],"health_thresholds":{"minimum_sample":50,"warning_error_rate":0.05,"critical_error_rate":0.2,"target_ttft_ms":3000,"warning_ttft_ms":8000,"critical_ttft_ms":20000,"warning_cache_rate":0.85,"critical_cache_rate":0.6,"error_weight":0.6,"ttft_weight":0.2,"cache_weight":0.2},"ignored_error_categories":["authentication","client_cancelled","content_policy","context_limit","group_access","model_unsupported","not_found","quota_or_balance"]}',strftime('%Y-%m-%dT%H:%M:%fZ','now'),NULL,1);
