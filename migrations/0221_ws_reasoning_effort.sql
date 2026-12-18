ALTER TABLE message_calls ADD COLUMN requested_reasoning_effort TEXT
    CHECK (requested_reasoning_effort IN ('minimal','low','medium','high','xhigh','max','ultra'));
ALTER TABLE message_calls ADD COLUMN reasoning_effort TEXT
    CHECK (reasoning_effort IN ('low','medium','high','xhigh'));
