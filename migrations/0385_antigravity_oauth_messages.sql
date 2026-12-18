DROP TRIGGER message_call_antigravity_messages_account;
CREATE TRIGGER message_call_antigravity_messages_account BEFORE INSERT ON message_calls
WHEN NEW.antigravity_messages=1 AND NOT EXISTS (
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform='antigravity'
        AND account_type IN ('upstream','oauth'))
BEGIN SELECT RAISE(ABORT,'incorrect Antigravity Messages account'); END;
