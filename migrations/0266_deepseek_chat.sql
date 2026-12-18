-- Earlier native receipts retain their tariff-derived platform.
ALTER TABLE message_calls ADD COLUMN chat_platform TEXT
    CHECK (chat_platform IS NULL OR (chat_upstream IS NOT NULL AND chat_platform='deepseek'));
CREATE TRIGGER message_call_chat_platform BEFORE UPDATE OF chat_platform ON message_calls
WHEN NEW.chat_platform IS NOT OLD.chat_platform
BEGIN SELECT RAISE(ABORT,'chat platform changed'); END;

INSERT INTO responses_text_price_models(model,version) VALUES
    ('deepseek-flash','deepseek-v4-flash-v1'),
    ('deepseek-v4-flash','deepseek-v4-flash-v1'),
    ('deepseek-v4-flash-vision-exp','deepseek-v4-flash-v1'),
    ('deepseek-v4-pro','deepseek-v4-pro-v1'),
    ('deepseek-v4-pro-0813','deepseek-v4-pro-v1');
