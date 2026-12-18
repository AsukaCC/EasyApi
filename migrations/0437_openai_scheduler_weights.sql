CREATE TABLE openai_scheduler_weights (
    name TEXT PRIMARY KEY CHECK (name IN (
        'openai_advanced_scheduler_weight_priority',
        'openai_advanced_scheduler_weight_load',
        'openai_advanced_scheduler_weight_queue',
        'openai_advanced_scheduler_weight_error_rate',
        'openai_advanced_scheduler_weight_ttft',
        'openai_advanced_scheduler_weight_reset',
        'openai_advanced_scheduler_weight_quota_headroom',
        'openai_advanced_scheduler_weight_upstream_cost',
        'openai_advanced_scheduler_weight_previous_response',
        'openai_advanced_scheduler_weight_session_sticky'
    )),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
ALTER TABLE panel_settings ADD COLUMN openai_advanced_scheduler_sticky_weighted_enabled TEXT;
