-- Keep the attribution after the actor is purged. Editing only these columns
-- preserves order identities and the wallet releases referencing cancellations.
ALTER TABLE payment_order_archives DROP COLUMN operator;
ALTER TABLE payment_order_archives ADD COLUMN historical_actor TEXT NOT NULL DEFAULT '';
UPDATE payment_order_archives SET historical_actor=actor_id;
ALTER TABLE payment_order_archives DROP COLUMN actor_id;
ALTER TABLE payment_order_archives RENAME COLUMN historical_actor TO actor_id;
ALTER TABLE payment_order_archives ADD COLUMN operator TEXT GENERATED ALWAYS AS
    (CASE actor_kind WHEN 'admin' THEN 'admin' ELSE 'user:' || actor_id END) VIRTUAL;

ALTER TABLE order_cancellations ADD COLUMN historical_actor TEXT NOT NULL DEFAULT '';
UPDATE order_cancellations SET historical_actor=actor_id;
ALTER TABLE order_cancellations DROP COLUMN actor_id;
ALTER TABLE order_cancellations RENAME COLUMN historical_actor TO actor_id;

CREATE TRIGGER archive_requires_actor BEFORE INSERT ON payment_order_archives
WHEN NOT EXISTS (SELECT 1 FROM users WHERE id=NEW.actor_id)
BEGIN SELECT RAISE(ABORT,'unknown order archive actor'); END;

CREATE TRIGGER cancellation_requires_actor BEFORE INSERT ON order_cancellations
WHEN NOT EXISTS (SELECT 1 FROM users WHERE id=NEW.actor_id)
BEGIN SELECT RAISE(ABORT,'unknown order cancellation actor'); END;

CREATE TRIGGER validate_archive_actor_change BEFORE UPDATE OF actor_id ON payment_order_archives
WHEN NEW.actor_id<>OLD.actor_id AND NOT EXISTS (SELECT 1 FROM users WHERE id=NEW.actor_id)
BEGIN SELECT RAISE(ABORT,'unknown order archive actor'); END;

CREATE TRIGGER validate_cancellation_actor_change BEFORE UPDATE OF actor_id ON order_cancellations
WHEN NEW.actor_id<>OLD.actor_id AND NOT EXISTS (SELECT 1 FROM users WHERE id=NEW.actor_id)
BEGIN SELECT RAISE(ABORT,'unknown order cancellation actor'); END;
