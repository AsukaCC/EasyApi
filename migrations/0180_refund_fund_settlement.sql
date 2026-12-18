ALTER TABLE refund_fund_reservations ADD COLUMN settlement TEXT CHECK(settlement IN ('capture','release'));
UPDATE refund_fund_reservations AS r SET settlement='release'
WHERE EXISTS (SELECT 1 FROM ticket_payment_refunds t
    WHERE t.id=r.refund_id AND t.order_id=r.order_id AND t.user_id=r.user_id AND t.status='FAILED')
AND (r.wallet_hold_id IS NULL OR EXISTS (SELECT 1 FROM refund_point_settlements s
    WHERE s.hold_id=r.wallet_hold_id AND s.action='release'))
AND (r.affiliate_refund_id IS NULL OR EXISTS (SELECT 1 FROM affiliate_refund_reservations a
    WHERE a.refund_id=r.affiliate_refund_id AND a.released=1 AND a.reverse_ledger_id IS NULL));
