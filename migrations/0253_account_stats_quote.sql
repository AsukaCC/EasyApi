-- Old receipts keep using their original customer/catalog basis.
ALTER TABLE message_calls ADD COLUMN account_stats_quote TEXT
    CHECK (account_stats_quote IS NULL OR
        (channel_id IS NOT NULL AND json_valid(account_stats_quote) AND json_type(account_stats_quote)='object'));

CREATE TRIGGER message_call_account_rule_immutable BEFORE UPDATE OF account_stats_quote ON message_calls
WHEN NEW.account_stats_quote IS NOT OLD.account_stats_quote
BEGIN
    SELECT RAISE(ABORT,'admitted account price is immutable');
END;
