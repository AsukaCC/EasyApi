-- NULL represents a missing legacy setting. Empty text represents an explicit clear.
ALTER TABLE panel_settings ADD COLUMN openai_oauth_scheduling_rate_multiplier TEXT;
