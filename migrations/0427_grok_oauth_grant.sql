-- A live HTTP-bridged WebSocket may continue across a verified OAuth refresh.
-- Every other credential replacement starts a distinct grant, even on an ABA edit.
ALTER TABLE upstream_account_data ADD COLUMN grok_oauth_grant_tag BLOB
    CHECK (grok_oauth_grant_tag IS NULL OR
           (typeof(grok_oauth_grant_tag)='blob' AND length(grok_oauth_grant_tag)=32));
CREATE TRIGGER grok_oauth_replace_grant AFTER UPDATE OF credential_tag ON upstream_account_data
WHEN NEW.credential_tag IS NOT OLD.credential_tag AND EXISTS (
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform='grok' AND account_type='oauth'
)
BEGIN
    UPDATE upstream_account_data SET grok_oauth_grant_tag=randomblob(32) WHERE account_id=NEW.account_id;
END;
