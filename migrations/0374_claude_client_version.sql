ALTER TABLE anthropic_gateway_settings RENAME TO anthropic_gateway_settings_0373;
CREATE TABLE anthropic_gateway_settings (
    name TEXT PRIMARY KEY CHECK(name IN (
        'enable_anthropic_cache_ttl_1h_injection', 'min_claude_code_version', 'max_claude_code_version',
        'claude_code_client_version', 'claude_code_client_version_synced'
    )),
    value TEXT NOT NULL
) STRICT;
INSERT INTO anthropic_gateway_settings SELECT name,value FROM anthropic_gateway_settings_0373;
DROP TABLE anthropic_gateway_settings_0373;
