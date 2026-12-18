-- Keep original settings text so legacy imports can reconcile absent and empty values.
ALTER TABLE panel_settings ADD COLUMN openai_low_upstream_rate_priority_enabled TEXT;
ALTER TABLE panel_settings ADD COLUMN openai_advanced_scheduler_enabled TEXT;
