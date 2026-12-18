CREATE TABLE ollama_cloud_usage_settings (
    name TEXT PRIMARY KEY CHECK(name = 'ollama_cloud_usage_settings'),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
