ALTER TABLE upstream_proxies ADD COLUMN deleted_at TEXT;

-- Both disabled and enabled proxies remain visible until archived. Historical
-- bindings and keyed aliases keep pointing at their original UUID.
CREATE VIEW current_upstream_proxies AS
    SELECT * FROM upstream_proxies WHERE deleted_at IS NULL;

CREATE VIEW current_upstream_proxy_refs AS
    SELECT r.tag, r.proxy_id FROM upstream_proxy_refs r
    JOIN current_upstream_proxies p ON p.id = r.proxy_id;
