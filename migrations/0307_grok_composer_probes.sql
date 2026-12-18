-- A sending receipt owns each image probe. No image, description or credential is persisted.
CREATE TABLE grok_composer_probes (
    receipt_id TEXT NOT NULL REFERENCES message_calls(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    usage_reported INTEGER CHECK (usage_reported IN (0,1)),
    input_tokens INTEGER CHECK (input_tokens BETWEEN 0 AND 256000),
    output_tokens INTEGER CHECK (output_tokens BETWEEN 0 AND 512),
    cached_tokens INTEGER CHECK (cached_tokens BETWEEN 0 AND input_tokens),
    write_tokens INTEGER CHECK (write_tokens BETWEEN 0 AND input_tokens - cached_tokens),
    PRIMARY KEY (receipt_id,ordinal),
    CHECK (input_tokens + output_tokens <= 256000),
    CHECK (usage_reported IS NOT 0 OR (input_tokens=0 AND output_tokens=0)),
    CHECK ((input_tokens IS NULL) = (usage_reported IS NULL)
       AND (input_tokens IS NULL) = (output_tokens IS NULL)
       AND (input_tokens IS NULL) = (cached_tokens IS NULL)
       AND (input_tokens IS NULL) = (write_tokens IS NULL))
) WITHOUT ROWID;

CREATE TRIGGER grok_composer_probe_start BEFORE INSERT ON grok_composer_probes
WHEN NOT EXISTS (SELECT 1 FROM message_calls WHERE id=NEW.receipt_id AND state='sending'
    AND chat_platform='grok' AND chat_upstream='/v1/chat/completions')
BEGIN
    SELECT RAISE(ABORT,'Composer probe requires active Chat receipt');
END;

CREATE TRIGGER grok_composer_probe_finish BEFORE UPDATE ON grok_composer_probes
WHEN OLD.usage_reported IS NOT NULL OR NEW.usage_reported IS NULL
    OR NEW.receipt_id <> OLD.receipt_id OR NEW.ordinal <> OLD.ordinal
    OR NOT EXISTS (SELECT 1 FROM message_calls WHERE id=OLD.receipt_id AND state='sending')
BEGIN
    SELECT RAISE(ABORT,'Composer probe already finished or receipt changed');
END;
