CREATE TABLE registration_email_blacklist (
    position INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE,
    inbox TEXT NOT NULL
) STRICT;
CREATE INDEX registration_email_blacklist_inbox ON registration_email_blacklist(inbox);

CREATE TABLE mcp_oauth_grants (
    id TEXT PRIMARY KEY NOT NULL,
    client_id TEXT NOT NULL,
    client_name TEXT NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_version INTEGER NOT NULL,
    resource TEXT NOT NULL,
    scope TEXT NOT NULL CHECK(scope IN ('user','admin')),
    read_only INTEGER NOT NULL DEFAULT 1 CHECK(read_only IN (0,1)),
    created_at_us INTEGER NOT NULL,
    expires_at_us INTEGER NOT NULL,
    last_used_at_us INTEGER,
    revoked_at_us INTEGER
) STRICT;
CREATE INDEX mcp_grants_user ON mcp_oauth_grants(user_id,created_at_us DESC);
CREATE TRIGGER revoke_mcp_grants_on_disable AFTER UPDATE OF status ON users
WHEN NEW.status='disabled' AND OLD.status <> 'disabled'
BEGIN
    UPDATE mcp_oauth_grants SET revoked_at_us=CAST(unixepoch('subsec')*1000000 AS INTEGER)
    WHERE user_id=NEW.id AND revoked_at_us IS NULL;
END;
