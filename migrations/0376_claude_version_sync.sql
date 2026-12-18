ALTER TABLE anthropic_gateway_settings RENAME TO anthropic_gateway_settings_0375;
CREATE TABLE anthropic_gateway_settings (
    name TEXT PRIMARY KEY CHECK(name IN (
        'enable_anthropic_cache_ttl_1h_injection', 'min_claude_code_version', 'max_claude_code_version',
        'claude_code_client_version', 'claude_code_client_version_synced', 'claude_code_version_auto_sync_enabled'
    )),
    value TEXT NOT NULL,
    synced_at INTEGER CHECK (synced_at IS NULL OR name='claude_code_client_version_synced')
) STRICT;
INSERT INTO anthropic_gateway_settings(name,value) SELECT name,value FROM anthropic_gateway_settings_0375;
DROP TABLE anthropic_gateway_settings_0375;
