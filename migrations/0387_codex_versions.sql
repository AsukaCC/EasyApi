CREATE TABLE codex_version_settings (
    name TEXT PRIMARY KEY CHECK (name IN ('openai_codex_client_version', 'openai_codex_client_version_synced', 'openai_codex_version_auto_sync_enabled')),
    value TEXT NOT NULL,
    synced_at INTEGER
) STRICT;
