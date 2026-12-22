ALTER TABLE panel_settings ADD COLUMN openai_upstream TEXT CHECK (openai_upstream IS NULL OR json_valid(openai_upstream));
ALTER TABLE panel_settings ADD COLUMN openai_warmup_minute INTEGER;
