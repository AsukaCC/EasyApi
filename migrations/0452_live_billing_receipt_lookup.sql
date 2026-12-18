-- A Live call hash identifies one provider call across all keys. Other requests
-- can legitimately reuse a request ID, so only the key-scoped primary key is unique.
CREATE INDEX usage_billing_request_tag ON usage_billing_keys(request_tag);
