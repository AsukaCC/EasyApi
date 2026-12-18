-- Keep all receipt values and debit fingerprints. Future Chat platforms are
-- identified by the selected account, independently of its wire protocol.
DROP TRIGGER message_call_chat_platform;
ALTER TABLE message_calls RENAME COLUMN chat_platform TO previous_chat_platform;
ALTER TABLE message_calls ADD COLUMN chat_platform TEXT
    CHECK(chat_platform IS NULL OR (chat_upstream IS NOT NULL AND length(chat_platform)>0));
UPDATE message_calls SET chat_platform=previous_chat_platform WHERE previous_chat_platform IS NOT NULL;
ALTER TABLE message_calls DROP COLUMN previous_chat_platform;
CREATE TRIGGER message_call_chat_platform BEFORE UPDATE OF chat_platform ON message_calls
WHEN NEW.chat_platform IS NOT OLD.chat_platform
BEGIN SELECT RAISE(ABORT,'chat platform changed'); END;
CREATE TRIGGER message_call_chat_platform_account BEFORE INSERT ON message_calls
WHEN NEW.chat_platform IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform=NEW.chat_platform)
BEGIN SELECT RAISE(ABORT,'incorrect chat account platform'); END;

INSERT INTO responses_text_price_models(model,version) VALUES
    ('glm-5.3','glm-5.3-text-v1'),
    ('glm-5.3-flash','glm-5.3-text-v1'),
    ('glm-5.2','glm-5.2-text-v1'),
    ('glm-5.1','glm-5.1-text-v1');
