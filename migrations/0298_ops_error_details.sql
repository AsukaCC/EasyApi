ALTER TABLE user_error_events ADD COLUMN ops_context TEXT CHECK(ops_context IS NULL OR json_valid(ops_context));

-- Each imported row belongs to exactly one authoritative projection. Its detail expires
-- in the same transaction. Unattributed CountTokens rows and owned probes are distinct.
CREATE TABLE ops_archived_error_details (
    id TEXT NOT NULL PRIMARY KEY,
    created_us INTEGER NOT NULL,
    user_id TEXT, key_id TEXT, group_id TEXT, account_id TEXT,
    client_status INTEGER, is_count_tokens INTEGER NOT NULL,
    record TEXT NOT NULL CHECK(json_type(record)='object'),
    error_id TEXT REFERENCES ops_imported_errors(id) ON DELETE CASCADE,
    owned_probe TEXT REFERENCES user_error_events(id) ON DELETE CASCADE,
    unowned_probe TEXT REFERENCES ops_unowned_count_errors(id) ON DELETE CASCADE,
    CHECK((error_id IS NOT NULL)+(owned_probe IS NOT NULL)+(unowned_probe IS NOT NULL)=1
        AND id=coalesce(error_id,owned_probe,unowned_probe))
) STRICT;
CREATE INDEX ops_archived_details_user ON ops_archived_error_details(user_id,id);
CREATE INDEX ops_archived_details_time ON ops_archived_error_details(created_us,id);
CREATE INDEX ops_archived_details_request ON ops_archived_error_details(record->>'$.request_id',created_us);
CREATE INDEX ops_archived_details_client ON ops_archived_error_details(record->>'$.client_request_id',created_us);
CREATE UNIQUE INDEX ops_archived_details_parent ON ops_archived_error_details(error_id) WHERE error_id IS NOT NULL;
CREATE UNIQUE INDEX ops_archived_details_owned ON ops_archived_error_details(owned_probe) WHERE owned_probe IS NOT NULL;
CREATE UNIQUE INDEX ops_archived_details_unowned ON ops_archived_error_details(unowned_probe) WHERE unowned_probe IS NOT NULL;

CREATE VIEW ops_readable_errors AS
SELECT id,created_us,user_id,key_id,group_id,account_id,client_status,is_count_tokens,record FROM ops_archived_error_details
UNION ALL
SELECT e.id,e.created_us,e.user_id,e.key_id,e.group_id,e.ops_context->>'$.account_id',e.status_code,e.is_count_tokens,
    json_patch(json_object(
        'phase',e.phase,'type',e.kind,'platform',e.platform,'model',e.model,
        'error_owner',CASE WHEN e.ops_provider=1 OR e.phase IN ('upstream','account_auth','network') THEN 'provider'
            WHEN e.phase IN ('request','auth') THEN 'client' ELSE 'platform' END,
        'error_source',CASE WHEN e.phase IN ('account_auth','network') THEN 'gateway' WHEN e.ops_provider=1 OR e.phase='upstream' THEN 'upstream_http'
            WHEN e.phase IN ('request','auth') THEN 'client_request' ELSE 'gateway' END,
        'severity',CASE WHEN e.kind IN ('invalid_request_error','authentication_error','billing_error','subscription_error') THEN 'P3'
            WHEN coalesce(e.upstream_status_code,e.status_code)>=500 OR coalesce(e.upstream_status_code,e.status_code)=429 THEN 'P1'
            WHEN coalesce(e.upstream_status_code,e.status_code)>=400 THEN 'P2' ELSE 'P3' END,
        'status_code',coalesce(e.upstream_status_code,e.status_code),'request_id','','client_request_id','',
        'message',e.message,'error_body',e.error_body,'is_business_limited',json(iif(e.ops_business_limited,'true','false')),
        'client_ip',e.client_ip,'request_path',e.endpoint,'stream',json(iif(e.stream,'true','false')),
        'inbound_endpoint',e.endpoint,'upstream_endpoint','','requested_model',e.model,'upstream_model','',
        'request_type',e.request_type,'user_agent',coalesce(e.user_agent,''),
        'auth_latency_ms',NULL,'routing_latency_ms',NULL,'upstream_latency_ms',NULL,'response_latency_ms',NULL,
        'time_to_first_token_ms',NULL),
        json_patch(json_object('upstream_status_code',e.upstream_status_code),coalesce(e.ops_context,'{}')))
FROM user_error_events e
WHERE NOT EXISTS(SELECT 1 FROM ops_archived_error_details d WHERE d.id=e.id)
  AND (e.monitor_request IS NOT NULL OR NOT EXISTS(SELECT 1 FROM legacy_error_manifest));

CREATE TABLE ops_error_detail_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL
) STRICT;
