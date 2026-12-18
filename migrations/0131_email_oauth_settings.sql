CREATE TABLE email_oauth_settings (
    provider TEXT PRIMARY KEY CHECK(provider IN ('github','google')),
    enabled TEXT,
    client_id TEXT,
    redirect_url TEXT,
    frontend_redirect_url TEXT,
    secret_envelope BLOB CHECK(secret_envelope IS NULL OR length(secret_envelope)>=40),
    secret_configured INTEGER NOT NULL DEFAULT 0 CHECK(secret_configured IN (0,1)),
    CHECK(secret_configured=0 OR secret_envelope IS NOT NULL)
) STRICT;
INSERT INTO email_oauth_settings(provider) VALUES ('github'),('google');
