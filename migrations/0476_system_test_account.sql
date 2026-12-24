-- Deliberately outside users and personal_keys. This identity has no login,
-- credentials, grants, wallet, subscription, or path into gateway authorization.
CREATE TABLE system_test_account (
    id TEXT PRIMARY KEY NOT NULL CHECK (id = 'system-test')
) STRICT;
INSERT INTO system_test_account(id) VALUES ('system-test');

-- Only controlled metadata is kept. Never persist headers, bodies, URLs or secrets.
CREATE TABLE system_test_requests (
    id TEXT PRIMARY KEY NOT NULL,
    actor_id TEXT NOT NULL DEFAULT 'system-test' REFERENCES system_test_account(id),
    request_id TEXT NOT NULL UNIQUE,
    purpose TEXT NOT NULL CHECK (purpose IN (
        'fingerprint','connection','quota','billing','moderation','proxy',
        'smtp','email','storage','image_storage'
    )),
    account_id TEXT,
    group_id TEXT,
    model TEXT NOT NULL,
    upstream_model TEXT,
    response_model TEXT,
    effort TEXT,
    endpoint TEXT NOT NULL,
    upstream_path TEXT,
    stream INTEGER NOT NULL CHECK(stream IN (0,1)),
    rate_e4 INTEGER NOT NULL DEFAULT 10000 CHECK(rate_e4 >= 0),
    created_us INTEGER NOT NULL,
    measured_us INTEGER,
    outcome TEXT CHECK(outcome IN ('success','failed','timeout','cancelled','interrupted')),
    duration_ms INTEGER CHECK(duration_ms >= 0),
    first_token_ms INTEGER CHECK(first_token_ms >= 0),
    input_tokens INTEGER NOT NULL DEFAULT 0 CHECK(input_tokens >= 0),
    output_tokens INTEGER NOT NULL DEFAULT 0 CHECK(output_tokens >= 0),
    cache_create INTEGER NOT NULL DEFAULT 0 CHECK(cache_create >= 0),
    cache_read INTEGER NOT NULL DEFAULT 0 CHECK(cache_read >= 0),
    base_cost TEXT NOT NULL DEFAULT '0.00000000',
    CHECK ((measured_us IS NULL) = (outcome IS NULL))
) STRICT;
CREATE INDEX system_test_time ON system_test_requests(measured_us,id);
CREATE INDEX system_test_upstream ON system_test_requests(account_id,measured_us,id);

-- Only administrative analysis combines tests with billed traffic. Keep personal
-- history, earnings, points, key statistics and historic charges independent.
CREATE VIEW admin_request_rows AS
SELECT r.*, 0 AS system_test FROM usage_report_rows r
UNION ALL
SELECT 0, t.id,t.actor_id,NULL,t.group_id,t.measured_us,
       t.model,6,'test',t.stream,0,NULL,'system',
       t.input_tokens,t.output_tokens,t.cache_create,t.cache_read,
       t.base_cost,'0.00000000',t.duration_ms,t.endpoint,0,
       CASE WHEN t.account_id IS NOT NULL THEN 'openai' END,t.account_id,t.request_id,
       t.model,coalesce(t.upstream_model,t.model),t.endpoint,t.upstream_path,
       t.response_model COLLATE NOCASE <> coalesce(t.upstream_model,t.model),
       t.base_cost,CAST(t.rate_e4 AS TEXT),0,1
FROM system_test_requests t WHERE t.measured_us IS NOT NULL;
