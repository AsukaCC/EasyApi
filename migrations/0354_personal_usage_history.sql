-- The public usage ID is also the row key in both original UIs.
-- Reject preexisting ambiguity in the migration transaction, without deleting or renaming entries.
CREATE TEMP TABLE check_usage_history_ids (collision INTEGER CONSTRAINT usage_history_id_conflict CHECK(collision=0));
INSERT INTO check_usage_history_ids SELECT 1 FROM message_calls a
WHERE EXISTS (SELECT 1 FROM legacy_usage_history h WHERE h.id=a.id) LIMIT 1;
DROP TABLE temp.check_usage_history_ids;

CREATE TRIGGER native_usage_id_on_insert BEFORE INSERT ON message_calls
WHEN EXISTS (SELECT 1 FROM legacy_usage_history WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'usage history ID conflict'); END;
CREATE TRIGGER native_usage_id_on_update BEFORE UPDATE OF id ON message_calls
WHEN EXISTS (SELECT 1 FROM legacy_usage_history WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'usage history ID conflict'); END;
CREATE TRIGGER legacy_usage_id_on_insert BEFORE INSERT ON legacy_usage_history
WHEN EXISTS (SELECT 1 FROM message_calls WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'usage history ID conflict'); END;
CREATE TRIGGER legacy_usage_id_on_update BEFORE UPDATE OF id ON legacy_usage_history
WHEN EXISTS (SELECT 1 FROM message_calls WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'usage history ID conflict'); END;

-- Common read projection for panel reports. Keep the source's numeric text
-- intact so the consumer can apply its original precision before summing.
CREATE VIEW personal_usage_history AS
SELECT 0 AS archived, m.id, m.user_id, m.key_id, m.group_id, m.measured_us,
       m.requested_model, m.raw_kind, m.kind, m.raw_stream, m.compaction,
       m.billing_type, m.mode, m.input_tokens, m.output_tokens, m.cache_create,
       m.cache_read, m.base_cost, m.actual_cost, m.duration_ms, m.endpoint,
       0 AS hide_old_test,
       (SELECT a.platform FROM upstream_accounts a WHERE a.id=m.account_id) AS account_platform
FROM visible_native_usage_history m
UNION ALL
SELECT 1, id, user_id, key_id, group_id, measured_us,
       requested_model, raw_kind, kind, raw_stream, compaction,
       billing_type, mode, input_tokens, output_tokens, cache_create,
       cache_read, base_cost, actual_cost, duration_ms, endpoint, hide_old_test,
       source_account_platform
FROM legacy_usage_history;
