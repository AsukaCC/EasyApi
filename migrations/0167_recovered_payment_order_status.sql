-- Retain cancellation receipts after a late provider payment restores the order.
DROP VIEW current_payment_orders;
CREATE VIEW current_payment_orders AS
SELECT r.*, CASE WHEN c.order_id IS NULL THEN r.status ELSE 'CANCELLED' END AS effective_status,
       c.created_at AS cancelled_at, c.released_plan_id
FROM visible_payment_orders r
LEFT JOIN order_cancellations c ON c.order_id=r.id AND r.status='PENDING';
