-- Retain promotional versions for settlement and historical usage after the cutoff.
INSERT INTO responses_text_price_models(model,version) VALUES
    ('gpt-6-astra','gpt-6-astra-v1'),
    ('gpt-6-astra','gpt-6-astra-long-v1'),
    ('gpt-6','gpt-6-astra-v1'),
    ('gpt-6','gpt-6-astra-long-v1'),
    ('gpt-6.1-sol','gpt-6.1-sol-v1'),
    ('gpt-6.1-sol','gpt-6.1-sol-long-v1'),
    ('gpt-6.1-terra','gpt-6.1-terra-v1'),
    ('gpt-6.1-terra','gpt-6.1-terra-long-v1'),
    ('gpt-6.2-sol','gpt-6.2-sol-v1'),
    ('gpt-6.2-sol','gpt-6.2-sol-long-v1'),
    ('gpt-6.2-sol','gpt-6.2-sol-promo-v1'),
    ('gpt-6.2-sol','gpt-6.2-sol-long-promo-v1'),
    ('gpt-6.2-astra','gpt-6.2-astra-v1'),
    ('gpt-6.2-astra','gpt-6.2-astra-long-v1'),
    ('gpt-6.2-astra','gpt-6.2-astra-promo-v1'),
    ('gpt-6.2-astra','gpt-6.2-astra-long-promo-v1');

CREATE TRIGGER message_call_ultrafast_promotion BEFORE INSERT ON message_calls
WHEN NEW.responses_service_tier IS NOT 'ultrafast' AND NEW.price_version IN (
    'gpt-6.2-astra-promo-v1','gpt-6.2-astra-long-promo-v1',
    'gpt-6.2-sol-promo-v1','gpt-6.2-sol-long-promo-v1'
)
BEGIN
    SELECT RAISE(ABORT,'promotional Responses price requires ultrafast');
END;
