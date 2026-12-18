-- Empty groups have been checked. NULL in an eligible legacy row requests backfill.
ALTER TABLE upstream_account_data ADD COLUMN ollama_usage_group TEXT
    CHECK (ollama_usage_group IS NULL OR length(ollama_usage_group) IN (0,64));
CREATE INDEX upstream_account_ollama_usage_group ON upstream_account_data(ollama_usage_group,account_id)
    WHERE ollama_usage_group<>'';
CREATE INDEX upstream_account_ollama_unprojected ON upstream_account_data(account_id)
    WHERE ollama_usage_group IS NULL;
