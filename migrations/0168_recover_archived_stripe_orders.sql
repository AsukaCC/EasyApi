ALTER TABLE payment_order_archives ADD COLUMN recover_on_payment INTEGER NOT NULL
    DEFAULT 0 CHECK(recover_on_payment IN (0,1));

DROP VIEW visible_payment_orders;
CREATE VIEW visible_payment_orders AS
SELECT r.* FROM payment_history_records r WHERE r.kind='order' AND r.deleted_us IS NULL
AND NOT EXISTS (SELECT 1 FROM payment_order_archives a WHERE a.order_id=r.id
    AND (a.recover_on_payment=0 OR r.status='CANCELLED'));

-- Only provider reconciliation sees a locally archived cancelled order.
CREATE VIEW reconcilable_payment_orders AS
SELECT * FROM current_payment_orders
UNION ALL
SELECT r.*, r.status AS effective_status, NULL AS cancelled_at, NULL AS released_plan_id
FROM payment_order_archives a JOIN payment_history_records r ON r.kind='order' AND r.id=a.order_id
WHERE a.recover_on_payment=1 AND r.status='CANCELLED' AND r.deleted_us IS NULL;
