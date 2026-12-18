-- NULL on pre-0285 archives: no original sample was captured on those runs.
ALTER TABLE monitor_imported_errors ADD COLUMN sample_category TEXT;
ALTER TABLE monitor_imported_errors ADD COLUMN sample_kind TEXT;
ALTER TABLE monitor_imported_errors ADD COLUMN sample_status INTEGER;
ALTER TABLE monitor_imported_errors ADD COLUMN sample_upstream INTEGER;
ALTER TABLE monitor_imported_errors ADD COLUMN sample_message TEXT;
ALTER TABLE monitor_imported_errors ADD COLUMN sample_tag TEXT;
ALTER TABLE monitor_imported_errors ADD COLUMN sample_has_request INTEGER CHECK(sample_has_request IN (0,1));
CREATE INDEX monitor_imported_latest ON monitor_imported_errors(request_tag,created_us,id);
CREATE INDEX monitor_native_latest ON user_error_events(monitor_request,created_us,id)
    WHERE is_count_tokens=0 AND (status_code>=400 OR kind='cyber_policy');
ALTER TABLE user_error_events ADD COLUMN monitor_sample TEXT;
ALTER TABLE user_error_events ADD COLUMN monitor_sample_tag TEXT;
ALTER TABLE user_error_events ADD COLUMN monitor_sample_category TEXT;
