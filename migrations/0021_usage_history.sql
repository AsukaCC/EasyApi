-- 0020 stored the upstream model, not the model name requested by the client.
-- Do not invent request metadata or replay billing during this upgrade.
ALTER TABLE message_calls ADD COLUMN requested_model TEXT;
ALTER TABLE message_calls ADD COLUMN duration_ms INTEGER CHECK(duration_ms IS NULL OR duration_ms>=0);
CREATE INDEX message_history_owner_time ON message_calls(user_id,measured_us,id) WHERE state='settled';
CREATE INDEX message_history_owner_model ON message_calls(user_id,requested_model,measured_us,id) WHERE state='settled';
