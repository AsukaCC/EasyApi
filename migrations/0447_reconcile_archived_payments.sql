-- Verification of a late payment needs the cancelled order even after archive.
-- Public, member and admin reads still go through the visibility-filtered views.
CREATE INDEX archived_payment_trade_lookup ON payment_history_records(trade_no)
WHERE kind='order' AND status='CANCELLED' AND deleted_us IS NOT NULL;

DROP VIEW reconcilable_payment_orders;
CREATE VIEW reconcilable_payment_orders AS
SELECT o.*, 0 AS restore_import FROM current_payment_orders o
UNION ALL
SELECT r.*, 'CANCELLED' AS effective_status, c.created_at AS cancelled_at, c.released_plan_id,
       (a.recover_on_payment=0) AS restore_import
FROM payment_order_archives a JOIN payment_history_records r ON r.kind='order' AND r.id=a.order_id
LEFT JOIN order_cancellations c ON c.order_id=r.id AND r.status='PENDING'
WHERE r.deleted_us IS NULL AND (r.status='CANCELLED' OR (a.recover_on_payment=0 AND c.order_id IS NOT NULL))
UNION ALL
SELECT r.*, r.status AS effective_status, NULL AS cancelled_at, NULL AS released_plan_id, 1 AS restore_import
FROM payment_history_records r
WHERE r.kind='order' AND r.status='CANCELLED' AND r.deleted_us IS NOT NULL;
