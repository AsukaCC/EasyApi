-- No historical requests, reservations or usage logs are inferred on upgrade.
CREATE TABLE message_calls (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id),
    key_id TEXT NOT NULL REFERENCES personal_keys(id), account_id TEXT NOT NULL REFERENCES upstream_accounts(id), group_id TEXT REFERENCES groups(id),
    request_tag BLOB NOT NULL CHECK(length(request_tag)=32), payload_tag BLOB NOT NULL CHECK(length(payload_tag)=32), explicit_id INTEGER NOT NULL CHECK(explicit_id IN (0,1)),
    model TEXT NOT NULL, rate_e8 INTEGER NOT NULL CHECK(rate_e8>=0), account_rate_e4 INTEGER NOT NULL CHECK(account_rate_e4>=0),
    meter_total INTEGER NOT NULL CHECK(meter_total IN (0,1)), meter_windows INTEGER NOT NULL CHECK(meter_windows IN (0,1)),
    timezone TEXT NOT NULL, estimate TEXT NOT NULL, created_us INTEGER NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('sending','metered','settled')), measured_us INTEGER,
    input_tokens INTEGER, output_tokens INTEGER, base_cost TEXT, actual_cost TEXT,
    CHECK((state='sending' AND measured_us IS NULL AND input_tokens IS NULL AND output_tokens IS NULL AND base_cost IS NULL AND actual_cost IS NULL)
       OR (state IN ('metered','settled') AND measured_us IS NOT NULL AND input_tokens IS NOT NULL AND input_tokens>=0 AND output_tokens IS NOT NULL AND output_tokens>=0 AND base_cost IS NOT NULL AND actual_cost IS NOT NULL)),
    UNIQUE(key_id,request_tag)
) STRICT;
CREATE INDEX message_inflight_user ON message_calls(user_id) WHERE state<>'settled';
CREATE INDEX message_inflight_account ON message_calls(account_id) WHERE state<>'settled';
CREATE INDEX message_recovery ON message_calls(measured_us,id) WHERE state='metered';
CREATE UNIQUE INDEX message_unkeyed_inflight ON message_calls(key_id,payload_tag) WHERE explicit_id=0 AND state<>'settled';
