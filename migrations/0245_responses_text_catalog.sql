-- Preserve the original price identity used in ledger fingerprints. OAuth can
-- now normalize an outgoing model independently of compact routing.
DROP TRIGGER message_call_price_identity;
ALTER TABLE message_calls RENAME COLUMN price_version TO prior_price_version;
ALTER TABLE message_calls RENAME COLUMN billing_model TO prior_billing_model;
ALTER TABLE message_calls ADD COLUMN billing_model TEXT
    CHECK (billing_model IS NULL OR (tariff='responses-mini-v1' AND model<>billing_model));
ALTER TABLE message_calls ADD COLUMN price_version TEXT
    CHECK (price_version IS NULL OR (tariff='responses-mini-v1' AND price_version<>''));
UPDATE message_calls SET billing_model=prior_billing_model,price_version=prior_price_version
    WHERE prior_price_version IS NOT NULL OR prior_billing_model IS NOT NULL;
ALTER TABLE message_calls DROP COLUMN prior_price_version;
ALTER TABLE message_calls DROP COLUMN prior_billing_model;

-- Empty version is the original unversioned Mini receipt.
CREATE TABLE responses_text_price_models (
    model TEXT NOT NULL, version TEXT NOT NULL, PRIMARY KEY (model,version)
) WITHOUT ROWID;
INSERT INTO responses_text_price_models(model,version) VALUES
    ('gpt-4.1-2025-04-14','gpt-4.1-2025-04-14-v1'),
    ('gpt-4.1-mini-2025-04-14','gpt-4.1-mini-2025-04-14-v1'),
    ('gpt-4.1-mini',''),
    ('gpt-4.1-mini-2025-04-14',''),
    ('gpt-4.1','gpt-4.1-v1'),
    ('gpt-4.1-2025-04-14','gpt-4.1-v1'),
    ('gpt-4.1-nano','gpt-4.1-nano-v1'),
    ('gpt-4.1-nano-2025-04-14','gpt-4.1-nano-v1'),
    ('gpt-5','gpt-5-v1'),
    ('gpt-5-2025-08-07','gpt-5-v1'),
    ('gpt-5-mini','gpt-5-mini-v1'),
    ('gpt-5-mini-2025-08-07','gpt-5-mini-v1'),
    ('gpt-5-nano','gpt-5-nano-v1'),
    ('gpt-5-nano-2025-08-07','gpt-5-nano-2025-08-07-v1'),
    ('gpt-5.1','gpt-5.1-v1'),
    ('gpt-5.1-2025-11-13','gpt-5.1-v1'),
    ('gpt-5-codex','gpt-5-codex-v1'),
    ('gpt-5.1-codex','gpt-5.1-codex-v1'),
    ('gpt-5.1-codex-mini','gpt-5.1-codex-mini-v1'),
    ('gpt-5.1-codex-max','gpt-5.1-codex-max-v1'),
    ('gpt-5.2','gpt-5.2-v1'),
    ('gpt-5.2-2025-12-11','gpt-5.2-v1'),
    ('gpt-5.2-codex','gpt-5.2-codex-v1'),
    ('gpt-5.3-codex','gpt-5.3-codex-v1'),
    ('gpt-5.3-codex-spark','gpt-5.3-codex-spark-v1');

CREATE TRIGGER message_call_price_insert BEFORE INSERT ON message_calls
WHEN NEW.tariff='responses-mini-v1' AND NOT EXISTS (
    SELECT 1 FROM responses_text_price_models
    WHERE model=coalesce(NEW.billing_model,NEW.model) AND version=coalesce(NEW.price_version,'')
)
BEGIN
    SELECT RAISE(ABORT,'unknown Responses billing model or price version');
END;
CREATE TRIGGER message_call_price_identity BEFORE UPDATE OF model,tariff,billing_model,price_version ON message_calls
WHEN NEW.model<>OLD.model OR NEW.tariff<>OLD.tariff OR NEW.billing_model IS NOT OLD.billing_model OR NEW.price_version IS NOT OLD.price_version
BEGIN
    SELECT RAISE(ABORT,'message call price identity is immutable');
END;
