-- For non-fallback source accounts, NULL means the route was not captured by
-- this candidate, an empty blob means direct, and a sealed record identifies a proxy.
ALTER TABLE legacy_account_kinds ADD COLUMN assigned_route BLOB
    CHECK (assigned_route IS NULL OR length(assigned_route)=0 OR length(assigned_route)>40);
