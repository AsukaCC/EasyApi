-- Configured group/channel prices and catalog-only receipts remain distinguishable.
-- NULL on older rows retains the admitted version and the original debit digest.
ALTER TABLE message_calls ADD COLUMN responses_catalog_quote TEXT
    CHECK (responses_catalog_quote IS NULL OR (tariff='responses-mini-v1'
        AND group_text_quote IS NULL AND json_valid(responses_catalog_quote)
        AND json_type(responses_catalog_quote)='object'));
ALTER TABLE message_calls ADD COLUMN responses_account_catalog_quote TEXT
    CHECK (responses_account_catalog_quote IS NULL OR (tariff='responses-mini-v1'
        AND account_stats_source IS 'catalog' AND json_valid(responses_account_catalog_quote)
        AND json_type(responses_account_catalog_quote)='object'));
CREATE TRIGGER message_call_responses_catalog_identity
BEFORE UPDATE OF responses_catalog_quote,responses_account_catalog_quote ON message_calls
WHEN NEW.responses_catalog_quote IS NOT OLD.responses_catalog_quote
    OR NEW.responses_account_catalog_quote IS NOT OLD.responses_account_catalog_quote
BEGIN
    SELECT RAISE(ABORT,'admitted Responses catalog price is immutable');
END;
