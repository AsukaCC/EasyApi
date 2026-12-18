CREATE TABLE grok_gateway_settings (
    name TEXT PRIMARY KEY CHECK(name IN ('grok_default_text_model','grok_cross_client_model_map_enabled','grok_default_base_url_mode')),
    value TEXT NOT NULL
) STRICT;
