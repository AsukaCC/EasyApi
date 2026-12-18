-- Freeze billing mode before an image is sent or a completed video is measured.
-- Recovery must use the receipt even if the deployment mode has since changed.
ALTER TABLE message_calls ADD COLUMN media_simple INTEGER NOT NULL DEFAULT 0 CHECK (
    media_simple=0 OR (media_simple=1 AND (price_version IS 'images-v2' OR price_version IS 'videos-v1')
        AND meter_total=0 AND meter_account=0 AND subscription_id IS NULL AND dynamic_rule IS NULL)
);
CREATE TRIGGER message_call_media_billing_mode BEFORE UPDATE OF media_simple ON message_calls
WHEN NEW.media_simple<>OLD.media_simple
BEGIN SELECT RAISE(ABORT,'media billing mode is immutable'); END;
