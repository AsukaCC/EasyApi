CREATE VIEW affiliate_wallet_point_events AS
SELECT id, user_id, 'credit' AS action, source_type, source_id,
       'affiliate invitation binding reward' AS notes, created_at_us,
       1 AS snapshot_version, '0.00000000' AS recharge_amount, amount AS bonus_amount,
       recharge_balance AS recharge_before, recharge_balance AS recharge_after,
       bonus_before, bonus_after
FROM affiliate_wallet_credits;
