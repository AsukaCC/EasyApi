-- Live request IDs are lowercase SHA-256 digests. Preserve duplicate history
-- so interrupted-close recovery can detect competing rows across keys.
CREATE INDEX legacy_live_usage_request_lookup ON legacy_usage_history((doc->>'request_id'), key_id)
WHERE length(doc->>'request_id')=64 AND (doc->>'request_id') NOT GLOB '*[^0-9a-f]*';

CREATE VIEW legacy_live_request_usage AS
SELECT id, key_id, raw_kind, doc->>'request_id' AS request_id
FROM legacy_usage_history
WHERE length(doc->>'request_id')=64 AND (doc->>'request_id') NOT GLOB '*[^0-9a-f]*';
