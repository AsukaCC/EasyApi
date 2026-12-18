-- Native installs have no default subscription grants until configured. A restored
-- source needs its own reconciled policy; never infer it from an opening wallet.
CREATE TABLE user_creation_policy (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), default_balance TEXT NOT NULL DEFAULT '0.00000000'
) STRICT;
INSERT INTO user_creation_policy(singleton) SELECT singleton FROM installation WHERE native_dispatch=1;
CREATE TRIGGER install_user_creation_policy AFTER INSERT ON installation WHEN NEW.native_dispatch=1 BEGIN
    INSERT INTO user_creation_policy(singleton) VALUES(NEW.singleton);
END;

-- Do not reconstruct past creations or credit pre-existing users during upgrade.
CREATE TABLE user_creation_audit (
    user_id TEXT PRIMARY KEY NOT NULL, actor_id TEXT NOT NULL, role TEXT NOT NULL CHECK(role IN ('admin','user')),
    created_at TEXT NOT NULL, initial_event_id TEXT UNIQUE REFERENCES admin_wallet_events(id)
) STRICT;
DROP VIEW admin_wallet_point_events;
CREATE VIEW admin_wallet_point_events AS
SELECT e.id,e.user_id,e.action,CASE WHEN a.initial_event_id IS NULL THEN 'admin_adjustment' ELSE 'user_initial_balance' END AS source_type,
       e.source_id,e.notes,e.created_at_us,1 AS snapshot_version,e.recharge_amount,e.bonus_amount,
       e.recharge_before,e.recharge_after,e.bonus_before,e.bonus_after
FROM admin_wallet_events e LEFT JOIN user_creation_audit a ON a.initial_event_id=e.id;
