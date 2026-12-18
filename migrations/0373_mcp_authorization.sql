CREATE TABLE mcp_client_signing_secret (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT;
CREATE TABLE mcp_oauth_codes (
    code_hash TEXT PRIMARY KEY,
    grant_id TEXT NOT NULL REFERENCES mcp_oauth_grants(id) ON DELETE CASCADE,
    redirect_uri TEXT NOT NULL,
    code_challenge TEXT NOT NULL,
    expires_at_us INTEGER NOT NULL,
    consumed_at_us INTEGER
) STRICT;
CREATE INDEX mcp_codes_grant ON mcp_oauth_codes(grant_id);
CREATE TABLE mcp_oauth_credentials (
    key_hash TEXT PRIMARY KEY,
    grant_id TEXT NOT NULL REFERENCES mcp_oauth_grants(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('access','refresh')),
    expires_at_us INTEGER NOT NULL,
    used_at_us INTEGER
) STRICT;
CREATE INDEX mcp_credentials_grant ON mcp_oauth_credentials(grant_id);
CREATE INDEX mcp_grants_expiry ON mcp_oauth_grants(expires_at_us);
