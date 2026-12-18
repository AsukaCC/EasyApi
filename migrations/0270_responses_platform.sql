-- Native Responses receipts also carry the platform of their selected account.
DROP TRIGGER message_call_chat_platform_account;
DROP TRIGGER message_call_chat_platform;
ALTER TABLE message_calls RENAME COLUMN chat_platform TO previous_chat_platform;
ALTER TABLE message_calls ADD COLUMN chat_platform TEXT CHECK(chat_platform IS NULL OR
    (length(chat_platform)>0 AND responses_http_stream IS NOT NULL AND compact_suffix IS NULL
     AND tariff<>'messages-v1'));
UPDATE message_calls SET chat_platform=previous_chat_platform WHERE previous_chat_platform IS NOT NULL;
ALTER TABLE message_calls DROP COLUMN previous_chat_platform;
CREATE TRIGGER message_call_chat_platform BEFORE UPDATE OF chat_platform ON message_calls
WHEN NEW.chat_platform IS NOT OLD.chat_platform
BEGIN SELECT RAISE(ABORT,'HTTP platform changed'); END;
CREATE TRIGGER message_call_chat_platform_account BEFORE INSERT ON message_calls
WHEN NEW.chat_platform IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND platform=NEW.chat_platform)
BEGIN SELECT RAISE(ABORT,'incorrect HTTP account platform'); END;
