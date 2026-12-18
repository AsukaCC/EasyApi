DROP VIEW refund_hold_point_events;
CREATE VIEW refund_hold_point_events AS
SELECT e.id,e.user_id,e.action,COALESCE(h.purpose,'payment_refund') AS source_type,
       e.source_id,e.notes,e.created_at_us,1 AS snapshot_version,
       e.recharge_amount,e.bonus_amount,e.recharge_before,e.recharge_after,e.bonus_before,e.bonus_after
FROM refund_wallet_events e
LEFT JOIN imported_refund_settlements s ON s.id=e.id
LEFT JOIN legacy_wallet_holds h ON h.id=s.hold_id AND h.reference_id=e.source_id AND h.user_id=e.user_id;
