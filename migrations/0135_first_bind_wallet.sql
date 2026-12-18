CREATE TABLE first_bind_wallet_credits (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id),
    provider TEXT NOT NULL,
    amount TEXT NOT NULL,
    recharge_balance TEXT NOT NULL,
    bonus_before TEXT NOT NULL,
    bonus_after TEXT NOT NULL,
    created_at_us INTEGER NOT NULL,
    UNIQUE(user_id,provider)
) STRICT;

DROP VIEW local_bonus_point_events;
CREATE VIEW local_bonus_point_events AS
SELECT * FROM affiliate_wallet_point_events
UNION ALL
SELECT id,user_id,'credit','user_initial_balance',user_id,'',created_at_us,1,
       '0.00000000',amount,'0.00000000','0.00000000','0.00000000',amount
FROM signup_wallet_credits
UNION ALL
SELECT id,user_id,'credit','promo_code',promo_id,notes,created_at_us,1,
       '0.00000000',amount,recharge_balance,recharge_balance,bonus_before,bonus_after
FROM promo_wallet_credits
UNION ALL
SELECT id,user_id,'credit','auth_source_first_bind',provider,'',created_at_us,1,
       '0.00000000',amount,recharge_balance,recharge_balance,bonus_before,bonus_after
FROM first_bind_wallet_credits;
