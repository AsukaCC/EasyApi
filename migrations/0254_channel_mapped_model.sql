ALTER TABLE message_calls ADD COLUMN channel_mapped_model TEXT
    CHECK (channel_mapped_model IS NULL OR (channel_id IS NOT NULL AND length(channel_mapped_model)>0));

CREATE TRIGGER message_call_channel_model_immutable BEFORE UPDATE OF channel_mapped_model ON message_calls
WHEN NEW.channel_mapped_model IS NOT OLD.channel_mapped_model
BEGIN
    SELECT RAISE(ABORT,'admitted channel model is immutable');
END;
