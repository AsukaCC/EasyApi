-- Keep all four receipt versions readable after the Ultrafast promotion ends.
INSERT INTO responses_text_price_models(model,version) VALUES
    ('gpt-6.3-astra','gpt-6.3-astra-v1'),
    ('gpt-6.3-astra','gpt-6.3-astra-long-v1'),
    ('gpt-6.3-astra','gpt-6.3-astra-promo-v1'),
    ('gpt-6.3-astra','gpt-6.3-astra-long-promo-v1');

CREATE TRIGGER message_call_astra63_promotion BEFORE INSERT ON message_calls
WHEN NEW.responses_service_tier IS NOT 'ultrafast' AND NEW.price_version IN (
    'gpt-6.3-astra-promo-v1','gpt-6.3-astra-long-promo-v1'
)
BEGIN
    SELECT RAISE(ABORT,'promotional Responses price requires ultrafast');
END;
