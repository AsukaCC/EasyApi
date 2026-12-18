CREATE TABLE codex_client_settings (
    name TEXT PRIMARY KEY CHECK (name IN (
        'min_codex_version','max_codex_version','codex_cli_only_blacklist',
        'codex_cli_only_whitelist','codex_cli_only_allow_app_server_clients',
        'codex_cli_only_engine_fingerprint_signals'
    )),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
