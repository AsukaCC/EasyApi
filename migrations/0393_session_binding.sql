-- A NULL digest preserves sessions issued before request binding was available.
ALTER TABLE auth_sessions ADD COLUMN binding_hash TEXT
    CHECK(binding_hash IS NULL OR length(binding_hash)=32);

CREATE TABLE session_security_settings (
    name TEXT PRIMARY KEY CHECK(name='session_binding_enabled'),
    value TEXT NOT NULL
) STRICT;
