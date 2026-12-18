-- Exactly one owner namespace per row. Preparing an opening is not a recharge.
CREATE TABLE wallet_balances (
    user_id TEXT UNIQUE REFERENCES users(id) ON DELETE CASCADE,
    staged_id TEXT UNIQUE REFERENCES legacy_user_stage(user_id) ON DELETE RESTRICT,
    recharge_balance TEXT NOT NULL DEFAULT '0.00000000',
    bonus_balance TEXT NOT NULL DEFAULT '0.00000000',
    frozen_recharge_balance TEXT NOT NULL DEFAULT '0.00000000' CHECK (substr(frozen_recharge_balance,1,1) <> '-'),
    frozen_bonus_balance TEXT NOT NULL DEFAULT '0.00000000' CHECK (substr(frozen_bonus_balance,1,1) <> '-'),
    total_recharged TEXT NOT NULL DEFAULT '0.00000000',
    CHECK ((user_id IS NULL) <> (staged_id IS NULL))
) STRICT;

-- Previous EasyApi versions had no live wallet or billing mutations.
INSERT INTO wallet_balances(user_id) SELECT id FROM users;
CREATE TRIGGER create_native_wallet AFTER INSERT ON users BEGIN
    INSERT INTO wallet_balances(user_id) VALUES (NEW.id);
END;
