-- Local operations overlay the immutable import. One event per order makes stock release idempotent.
CREATE TABLE order_cancellations (
    id TEXT PRIMARY KEY NOT NULL, order_id TEXT NOT NULL UNIQUE REFERENCES legacy_order_inventory(id),
    source_id TEXT NOT NULL, actor_id TEXT NOT NULL REFERENCES users(id), actor_kind TEXT NOT NULL CHECK(actor_kind IN ('admin','user')),
    released_plan_id TEXT REFERENCES legacy_plan_stock(id), created_us INTEGER NOT NULL, created_at TEXT NOT NULL
) STRICT;
CREATE INDEX stock_released_by_plan ON order_cancellations(released_plan_id) WHERE released_plan_id IS NOT NULL;
CREATE VIEW current_plan_stock AS SELECT p.id,p.stock_quantity,p.stock_frozen-(SELECT count(*) FROM order_cancellations c WHERE c.released_plan_id=p.id) AS stock_frozen FROM legacy_plan_stock p;
CREATE VIEW current_order_inventory AS SELECT o.id,o.plan_id,CASE WHEN c.released_plan_id IS NOT NULL THEN 'RELEASED' ELSE o.inventory_status END AS inventory_status,
    o.reserved_us,o.consumed_us,CASE WHEN c.released_plan_id IS NOT NULL THEN c.created_us ELSE o.released_us END AS released_us
    FROM legacy_order_inventory o LEFT JOIN order_cancellations c ON c.order_id=o.id;

CREATE TABLE order_wallet_releases (
    id TEXT PRIMARY KEY NOT NULL, order_id TEXT NOT NULL UNIQUE REFERENCES order_cancellations(order_id),
    hold_id TEXT NOT NULL UNIQUE REFERENCES legacy_wallet_holds(id), user_id TEXT NOT NULL REFERENCES users(id),
    amount TEXT NOT NULL, recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL, recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL, created_at_us INTEGER NOT NULL
) STRICT;
CREATE INDEX order_wallet_release_owner ON order_wallet_releases(user_id,created_at_us DESC,id DESC);
CREATE TRIGGER release_wallet_id_on_insert BEFORE INSERT ON order_wallet_releases WHEN EXISTS(SELECT 1 FROM legacy_wallet_history WHERE id=NEW.id) OR EXISTS(SELECT 1 FROM admin_wallet_events WHERE id=NEW.id) BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;
CREATE TRIGGER keep_release_id_admin BEFORE INSERT ON admin_wallet_events WHEN EXISTS(SELECT 1 FROM order_wallet_releases WHERE id=NEW.id) BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;
CREATE TRIGGER keep_release_id_legacy BEFORE INSERT ON legacy_wallet_history WHEN EXISTS(SELECT 1 FROM order_wallet_releases WHERE id=NEW.id) BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;
CREATE VIEW current_order_wallet_holds AS SELECT h.id,h.user_id,h.purpose,h.reference_id,
   CASE WHEN r.id IS NOT NULL THEN 'released' ELSE h.status END AS status,h.amount,h.recharge_amount,h.bonus_amount FROM legacy_wallet_holds h LEFT JOIN order_wallet_releases r ON r.hold_id=h.id;
CREATE VIEW release_point_events AS SELECT id,user_id,'release' AS action,'subscription_order' AS source_type,order_id AS source_id,'release wallet hold' AS notes,created_at_us,1 AS snapshot_version,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after FROM order_wallet_releases;
DROP VIEW restored_wallet_history;
CREATE VIEW restored_wallet_history AS SELECT id,user_id,action,amount,source_id,notes,created_at_us FROM legacy_wallet_history UNION ALL SELECT id,user_id,action,amount,source_id,notes,created_at_us FROM admin_wallet_events UNION ALL SELECT id,user_id,'release',amount,order_id,'release wallet hold',created_at_us FROM order_wallet_releases;
DROP VIEW restored_wallet_point_events;
CREATE VIEW restored_wallet_point_events AS SELECT h.id,h.user_id,h.action,p.source_type,h.source_id,h.notes,h.created_at_us,p.snapshot_version,p.recharge_amount,p.bonus_amount,p.recharge_before,p.recharge_after,p.bonus_before,p.bonus_after FROM legacy_wallet_history h JOIN legacy_point_details p ON p.id=h.id UNION ALL SELECT * FROM admin_wallet_point_events UNION ALL SELECT * FROM release_point_events;

CREATE VIEW current_payment_orders AS
SELECT r.*,r.status AS effective_status,NULL AS cancelled_at,NULL AS released_plan_id FROM visible_payment_orders r WHERE NOT EXISTS(SELECT 1 FROM order_cancellations c WHERE c.order_id=r.id)
UNION ALL SELECT r.*,'CANCELLED',c.created_at,c.released_plan_id FROM order_cancellations c JOIN visible_payment_orders r ON r.id=c.order_id;
