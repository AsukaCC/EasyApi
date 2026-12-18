DROP VIEW affiliate_wallet_point_events;
CREATE VIEW affiliate_wallet_point_events AS
SELECT id, user_id,
       CASE WHEN source_type='affiliate_transfer' THEN 'bonus' ELSE 'credit' END AS action,
       source_type, source_id,
       CASE WHEN source_type='affiliate_transfer' THEN 'affiliate quota transfer'
            ELSE 'affiliate invitation binding reward' END AS notes,
       created_at_us, 1 AS snapshot_version, '0.00000000' AS recharge_amount,
       amount AS bonus_amount, recharge_balance AS recharge_before, recharge_balance AS recharge_after,
       bonus_before, bonus_after
FROM affiliate_wallet_credits;
