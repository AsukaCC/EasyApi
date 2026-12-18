-- NULL preserves historical catalog receipts and their debit fingerprints.
ALTER TABLE message_calls ADD COLUMN group_text_quote TEXT
    CHECK(group_text_quote IS NULL OR (tariff='responses-mini-v1' AND group_id IS NOT NULL
        AND json_valid(group_text_quote) AND json_type(group_text_quote)='object'));

CREATE TRIGGER message_call_group_quote_identity
BEFORE UPDATE OF group_text_quote ON message_calls
WHEN NEW.group_text_quote IS NOT OLD.group_text_quote
BEGIN
    SELECT RAISE(ABORT,'admitted group quote is immutable');
END;
