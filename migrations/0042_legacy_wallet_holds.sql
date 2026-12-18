-- Historical observations, not executable refund commands.
CREATE TABLE legacy_wallet_holds (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id),
    purpose TEXT NOT NULL, reference_id TEXT NOT NULL, status TEXT NOT NULL,
    amount TEXT NOT NULL, bonus_amount TEXT NOT NULL, recharge_amount TEXT NOT NULL,
    refunded_amount TEXT NOT NULL, refunded_bonus_amount TEXT NOT NULL, refunded_recharge_amount TEXT NOT NULL,
    created_at_us INTEGER NOT NULL, updated_at_us INTEGER NOT NULL, UNIQUE(purpose, reference_id)
) STRICT;
CREATE INDEX legacy_hold_by_user ON legacy_wallet_holds(user_id,status);
CREATE TABLE legacy_hold_allocations (
    id TEXT PRIMARY KEY NOT NULL, hold_id TEXT NOT NULL REFERENCES legacy_wallet_holds(id),
    bonus_grant_id TEXT NOT NULL REFERENCES wallet_bonus_grants(id), amount TEXT NOT NULL,
    refunded_amount TEXT NOT NULL, created_at_us INTEGER NOT NULL, UNIQUE(hold_id,bonus_grant_id)
) STRICT;
CREATE INDEX legacy_allocation_by_grant ON legacy_hold_allocations(bonus_grant_id);
CREATE TABLE legacy_payment_refunds (
    id TEXT PRIMARY KEY NOT NULL, order_id TEXT NOT NULL, user_id TEXT NOT NULL REFERENCES users(id),
    ticket_id TEXT, wallet_hold_id TEXT REFERENCES legacy_wallet_holds(id),
    source TEXT NOT NULL, status TEXT NOT NULL, currency TEXT NOT NULL,
    requested_principal_amount TEXT NOT NULL, principal_amount TEXT NOT NULL, fee_amount TEXT NOT NULL,
    refund_fee_rate TEXT NOT NULL, refund_fee_amount TEXT NOT NULL, gateway_amount TEXT NOT NULL,
    base_points TEXT NOT NULL, bonus_points TEXT NOT NULL, affiliate_rebate_points TEXT NOT NULL,
    bonus_expired_offset TEXT NOT NULL, target_principal_amount TEXT NOT NULL, target_fee_amount TEXT NOT NULL,
    target_refund_fee_amount TEXT NOT NULL, target_base_points TEXT NOT NULL, target_bonus_points TEXT NOT NULL,
    target_affiliate_points TEXT NOT NULL, submitted_at_us INTEGER, settled_at_us INTEGER,
    created_at_us INTEGER NOT NULL, updated_at_us INTEGER NOT NULL
) STRICT;
CREATE INDEX legacy_refund_by_order ON legacy_payment_refunds(order_id);
CREATE INDEX legacy_refund_by_hold ON legacy_payment_refunds(wallet_hold_id);
CREATE TABLE legacy_hold_openings (
    user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id), opening_bonus TEXT NOT NULL, opening_recharge TEXT NOT NULL,
    held_bonus TEXT NOT NULL, held_recharge TEXT NOT NULL, matches_opening INTEGER NOT NULL
    CHECK(matches_opening IN (0,1) AND matches_opening=(opening_bonus=held_bonus AND opening_recharge=held_recharge))
) STRICT;
CREATE TABLE legacy_hold_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL,
    holds INTEGER NOT NULL, allocations INTEGER NOT NULL, payment_refunds INTEGER NOT NULL,
    owners_with_difference INTEGER NOT NULL, grants_with_difference INTEGER NOT NULL,
    held_refunds_with_unallocated_bonus INTEGER NOT NULL
) STRICT;
CREATE TABLE legacy_hold_grant_differences (
    grant_id TEXT PRIMARY KEY NOT NULL REFERENCES wallet_bonus_grants(id),
    frozen_amount TEXT NOT NULL, held_allocated TEXT NOT NULL CHECK(held_allocated<>frozen_amount)
) STRICT;
