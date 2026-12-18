CREATE TABLE signup_wallet_credits (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL UNIQUE REFERENCES users(id),
    digest BLOB NOT NULL UNIQUE CHECK(length(digest)=32),
    amount TEXT NOT NULL,
    created_at_us INTEGER NOT NULL
) STRICT;

CREATE VIEW local_bonus_point_events AS
SELECT * FROM affiliate_wallet_point_events
UNION ALL
SELECT id,user_id,'credit','user_initial_balance',user_id,'',created_at_us,1,
       '0.00000000',amount,'0.00000000','0.00000000','0.00000000',amount
FROM signup_wallet_credits;
