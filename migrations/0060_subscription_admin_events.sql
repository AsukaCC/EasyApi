-- Record only confirmed local state transitions, never infer an actor for imported history.
CREATE TABLE subscription_admin_events (
    id INTEGER PRIMARY KEY, actor_id TEXT NOT NULL, subscription_id TEXT NOT NULL,
    action TEXT NOT NULL CHECK(action IN ('revoke','restore')), at_us INTEGER NOT NULL,
    revoked_at_us INTEGER NOT NULL, old_status TEXT NOT NULL, new_status TEXT NOT NULL
) STRICT;
CREATE INDEX subscription_admin_history ON subscription_admin_events(subscription_id,id);
