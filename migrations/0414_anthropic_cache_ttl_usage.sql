-- Historic receipts retain their recorded buckets and the previous display flag.
ALTER TABLE message_calls ADD COLUMN cache_ttl_overridden INTEGER NOT NULL DEFAULT 0
  CHECK (cache_ttl_overridden IN (0, 1) AND (cache_ttl_overridden=0 OR
    (state IN ('metered','settled') AND tariff='messages-v1' AND haiku_5m+haiku_1h>0)));

CREATE TRIGGER message_call_cache_ttl_classification BEFORE UPDATE OF cache_ttl_overridden ON message_calls
WHEN NEW.cache_ttl_overridden<>OLD.cache_ttl_overridden
  AND NOT (OLD.state='sending' AND NEW.state='metered')
BEGIN SELECT RAISE(ABORT,'cache TTL classification requires a terminal meter'); END;
