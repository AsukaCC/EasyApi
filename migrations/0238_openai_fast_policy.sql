-- Preserve the source setting verbatim, including missing, empty or malformed JSON.
ALTER TABLE panel_settings ADD COLUMN openai_fast_policy_settings TEXT;
