-- The public transaction ID is also the row key in both original UIs.
-- Reject preexisting ambiguity in the migration transaction, without deleting or renaming entries.
CREATE TEMP TABLE check_wallet_history_ids (collision INTEGER CONSTRAINT wallet_history_id_conflict CHECK(collision=0));
INSERT INTO check_wallet_history_ids SELECT 1 FROM admin_wallet_events a
WHERE EXISTS (SELECT 1 FROM legacy_wallet_history h WHERE h.id=a.id) LIMIT 1;
DROP TABLE temp.check_wallet_history_ids;

CREATE TRIGGER admin_wallet_id_on_insert BEFORE INSERT ON admin_wallet_events
WHEN EXISTS (SELECT 1 FROM legacy_wallet_history WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;
CREATE TRIGGER admin_wallet_id_on_update BEFORE UPDATE OF id ON admin_wallet_events
WHEN EXISTS (SELECT 1 FROM legacy_wallet_history WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;
CREATE TRIGGER legacy_wallet_id_on_insert BEFORE INSERT ON legacy_wallet_history
WHEN EXISTS (SELECT 1 FROM admin_wallet_events WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;
CREATE TRIGGER legacy_wallet_id_on_update BEFORE UPDATE OF id ON legacy_wallet_history
WHEN EXISTS (SELECT 1 FROM admin_wallet_events WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'wallet history ID conflict'); END;

CREATE VIEW restored_wallet_history AS
SELECT id,user_id,action,amount,source_id,notes,created_at_us FROM legacy_wallet_history
UNION ALL
SELECT id,user_id,action,amount,source_id,notes,created_at_us FROM admin_wallet_events;

CREATE VIEW admin_wallet_point_events AS
SELECT id,user_id,action,'admin_adjustment' AS source_type,source_id,notes,created_at_us,
       1 AS snapshot_version,recharge_amount,bonus_amount,recharge_before,recharge_after,bonus_before,bonus_after
FROM admin_wallet_events;

CREATE VIEW restored_wallet_point_events AS
SELECT h.id,h.user_id,h.action,p.source_type,h.source_id,h.notes,h.created_at_us,p.snapshot_version,
       p.recharge_amount,p.bonus_amount,p.recharge_before,p.recharge_after,p.bonus_before,p.bonus_after
FROM legacy_wallet_history h JOIN legacy_point_details p ON p.id=h.id
UNION ALL
SELECT * FROM admin_wallet_point_events;
