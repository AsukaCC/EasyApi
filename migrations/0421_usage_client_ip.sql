-- Older native receipts did not capture the request address.
ALTER TABLE message_calls ADD COLUMN ip_address TEXT;
CREATE INDEX message_calls_latest_ip ON message_calls(user_id,key_id,measured_us DESC,id DESC)
    WHERE state='settled' AND ip_address IS NOT NULL;
CREATE INDEX legacy_history_latest_ip ON legacy_usage_history(user_id,key_id,measured_us DESC,id DESC)
    WHERE (doc->>'ip_address')<>'';
