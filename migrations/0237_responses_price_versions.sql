-- The 0029 tariff column also identifies the protocol in existing constraints and views.
-- Existing receipts get two NULLs, retaining their original pricing and ledger fingerprint.
ALTER TABLE message_calls ADD COLUMN billing_model TEXT
    CHECK (billing_model IS NULL OR (tariff='responses-mini-v1' AND compact_suffix IS NOT NULL AND billing_model<>model));
ALTER TABLE message_calls ADD COLUMN price_version TEXT
    CHECK (price_version IS NULL OR (tariff='responses-mini-v1' AND (
        (price_version='gpt-4.1-v1' AND coalesce(billing_model,model) IN ('gpt-4.1','gpt-4.1-2025-04-14')) OR
        (price_version='gpt-4.1-nano-v1' AND coalesce(billing_model,model) IN ('gpt-4.1-nano','gpt-4.1-nano-2025-04-14'))
    )));

-- Account failover replaces a sending receipt inside the admission transaction.
-- Once admitted, its pricing identity must never change during metering or recovery.
CREATE TRIGGER message_call_price_identity BEFORE UPDATE OF model, tariff, billing_model, price_version ON message_calls
WHEN NEW.model <> OLD.model OR NEW.tariff <> OLD.tariff
    OR NEW.billing_model IS NOT OLD.billing_model OR NEW.price_version IS NOT OLD.price_version
BEGIN
    SELECT RAISE(ABORT,'message call price identity is immutable');
END;
