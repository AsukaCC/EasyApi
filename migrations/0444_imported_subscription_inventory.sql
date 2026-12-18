-- Preserve the opening stock snapshot alongside each committed fulfillment.
CREATE TABLE imported_subscription_stock_consumptions (
    order_id TEXT PRIMARY KEY NOT NULL REFERENCES legacy_order_inventory(id),
    plan_id TEXT NOT NULL REFERENCES legacy_plan_stock(id),
    previous_status TEXT NOT NULL CHECK(previous_status IN ('RESERVED','RELEASED')),
    consumed_us INTEGER NOT NULL
) STRICT;
CREATE INDEX imported_consumption_plan ON imported_subscription_stock_consumptions(plan_id,previous_status);

DROP VIEW current_order_inventory;
CREATE VIEW current_order_inventory AS
SELECT i.id,i.plan_id,
    CASE WHEN s.order_id IS NOT NULL THEN 'CONSUMED'
         WHEN c.released_plan_id IS NOT NULL THEN 'RELEASED' ELSE i.inventory_status END AS inventory_status,
    i.reserved_us,coalesce(s.consumed_us,i.consumed_us) AS consumed_us,
    CASE WHEN s.order_id IS NULL THEN coalesce(c.created_us,i.released_us) END AS released_us
FROM legacy_order_inventory i
LEFT JOIN order_cancellations c ON c.order_id=i.id AND c.released_plan_id IS NOT NULL
LEFT JOIN imported_subscription_stock_consumptions s ON s.order_id=i.id;

DROP VIEW current_plan_stock;
CREATE VIEW current_plan_stock AS
SELECT p.id,CASE WHEN m.id IS NULL THEN p.stock_quantity ELSE m.stock_quantity END AS stock_quantity,
    p.stock_frozen-(SELECT count(*) FROM order_cancellations c WHERE c.released_plan_id=p.id)
                  -(SELECT count(*) FROM imported_subscription_stock_consumptions s
                    WHERE s.plan_id=p.id AND s.previous_status='RESERVED') AS stock_frozen
FROM legacy_plan_stock p LEFT JOIN managed_payment_plans m USING(id);
