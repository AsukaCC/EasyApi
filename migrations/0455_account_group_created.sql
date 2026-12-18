-- Earlier releases did not record when a destination membership was created.
-- A matching source ID alone cannot distinguish an original binding from a later rebind.
ALTER TABLE upstream_account_groups ADD COLUMN created_us INTEGER;

CREATE TRIGGER stamp_new_account_group AFTER INSERT ON upstream_account_groups
WHEN NEW.created_us IS NULL
BEGIN
    UPDATE upstream_account_groups
    SET created_us=unixepoch()*1000000+CAST(substr(strftime('%f','now'),4,3) AS INTEGER)*1000
    WHERE account_id=NEW.account_id AND group_id=NEW.group_id;
END;
