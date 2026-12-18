ALTER TABLE message_calls ADD COLUMN antigravity_messages INTEGER NOT NULL DEFAULT 0
    CHECK (antigravity_messages IN (0,1) AND
        (antigravity_messages=0 OR (tariff='messages-v1' AND chat_platform IS NULL AND web_search_emulated=0)));
CREATE TRIGGER message_call_antigravity_messages_account BEFORE INSERT ON message_calls
WHEN NEW.antigravity_messages=1 AND NOT EXISTS (
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform='antigravity' AND account_type='upstream')
BEGIN SELECT RAISE(ABORT,'incorrect Antigravity Messages account'); END;
CREATE TRIGGER message_call_antigravity_messages_identity BEFORE UPDATE OF antigravity_messages ON message_calls
WHEN NEW.antigravity_messages<>OLD.antigravity_messages
BEGIN SELECT RAISE(ABORT,'Messages platform changed'); END;
