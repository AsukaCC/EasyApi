CREATE TABLE anthropic_gateway_settings (
    name TEXT PRIMARY KEY CHECK(name = 'enable_anthropic_cache_ttl_1h_injection'),
    value TEXT NOT NULL
) STRICT;
