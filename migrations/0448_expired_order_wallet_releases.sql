-- Cancellation and timeout release the same hold. The late debit has its own
-- ledger entry, keyed by the order, and may follow either release.
CREATE TEMP TABLE saved_order_wallet_releases AS SELECT * FROM order_wallet_releases;
DROP TABLE order_wallet_releases;
CREATE TABLE order_wallet_releases (
    id TEXT PRIMARY KEY NOT NULL,
    order_id TEXT NOT NULL UNIQUE REFERENCES legacy_order_inventory(id),
    hold_id TEXT NOT NULL UNIQUE REFERENCES legacy_wallet_holds(id),
    user_id TEXT NOT NULL REFERENCES users(id),
    amount TEXT NOT NULL, recharge_amount TEXT NOT NULL, bonus_amount TEXT NOT NULL,
    recharge_before TEXT NOT NULL, recharge_after TEXT NOT NULL,
    bonus_before TEXT NOT NULL, bonus_after TEXT NOT NULL, created_at_us INTEGER NOT NULL,
    reason TEXT NOT NULL DEFAULT 'cancelled' CHECK(reason IN ('cancelled','expired')),
    cancelled_order_id TEXT GENERATED ALWAYS AS
        (CASE WHEN reason='cancelled' THEN order_id END) VIRTUAL REFERENCES order_cancellations(order_id)
) STRICT;
INSERT INTO order_wallet_releases
SELECT s.*, 'cancelled' FROM saved_order_wallet_releases s;
DROP TABLE saved_order_wallet_releases;

CREATE INDEX order_wallet_release_owner ON order_wallet_releases(user_id,created_at_us DESC,id DESC);
CREATE TRIGGER release_wallet_id_on_insert BEFORE INSERT ON order_wallet_releases
WHEN EXISTS(SELECT 1 FROM legacy_wallet_history WHERE id=NEW.id)
  OR EXISTS(SELECT 1 FROM admin_wallet_events WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;
CREATE TRIGGER require_expired_order_for_release BEFORE INSERT ON order_wallet_releases
WHEN NEW.reason='expired' AND NOT EXISTS (
    SELECT 1 FROM payment_history_records
    WHERE kind='order' AND id=NEW.order_id AND parent=NEW.user_id AND status='EXPIRED' AND order_type='subscription'
)
BEGIN SELECT RAISE(ABORT,'expired subscription order required'); END;
