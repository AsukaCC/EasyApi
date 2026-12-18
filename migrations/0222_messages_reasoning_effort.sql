ALTER TABLE message_calls ADD COLUMN effective_effort TEXT
    CHECK (effective_effort IN ('low','medium','high','xhigh','max'));
UPDATE message_calls SET effective_effort = reasoning_effort WHERE reasoning_effort IS NOT NULL;
ALTER TABLE message_calls DROP COLUMN reasoning_effort;
ALTER TABLE message_calls RENAME COLUMN effective_effort TO reasoning_effort;
