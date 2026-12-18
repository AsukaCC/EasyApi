-- A previous user-history archive cannot certify administrative-only fields.
ALTER TABLE legacy_usage_history ADD COLUMN admin_doc TEXT CHECK(admin_doc IS NULL OR json_valid(admin_doc));
CREATE TABLE legacy_admin_usage_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    records INTEGER NOT NULL CHECK(records>=0)
) STRICT;
ALTER TABLE message_calls ADD COLUMN response_model TEXT;
ALTER TABLE message_calls ADD COLUMN upstream_request_id TEXT;
CREATE INDEX message_history_time ON message_calls(measured_us,id) WHERE state='settled';
CREATE INDEX legacy_history_all_time ON legacy_usage_history(measured_us,id);
CREATE INDEX legacy_history_missing_admin ON legacy_usage_history(id) WHERE admin_doc IS NULL;
