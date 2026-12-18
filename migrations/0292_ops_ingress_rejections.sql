CREATE TABLE ops_ingress_reject_aggregates (
    id TEXT PRIMARY KEY NOT NULL,
    bucket_us INTEGER NOT NULL,
    reject_reason TEXT NOT NULL,
    route_family TEXT NOT NULL,
    protocol TEXT NOT NULL,
    client_ip TEXT NOT NULL,
    user_id TEXT NOT NULL,
    api_key_id TEXT NOT NULL,
    request_count INTEGER NOT NULL CHECK(request_count>=0),
    first_us INTEGER NOT NULL,
    last_us INTEGER NOT NULL,
    created_us INTEGER NOT NULL,
    updated_us INTEGER NOT NULL,
    UNIQUE(bucket_us,reject_reason,route_family,protocol,client_ip,user_id,api_key_id)
) STRICT;
CREATE INDEX ingress_reject_bucket ON ops_ingress_reject_aggregates(bucket_us DESC,id DESC);
CREATE INDEX ingress_reject_reason ON ops_ingress_reject_aggregates(reject_reason,bucket_us DESC);
CREATE INDEX ingress_reject_ip ON ops_ingress_reject_aggregates(client_ip,bucket_us DESC);
CREATE TABLE ops_ingress_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    source_id TEXT NOT NULL
) STRICT;
