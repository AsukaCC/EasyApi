CREATE TABLE model_fallback_settings (
    name TEXT PRIMARY KEY CHECK(name IN ('enable_model_fallback','fallback_model_anthropic','fallback_model_openai')),
    value TEXT NOT NULL
) STRICT;
