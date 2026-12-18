-- Persist wallet adjustments as used vouchers. Reporting and changes to the
-- voucher never reapply the financial transaction.
INSERT INTO redeem_codes(id,code,type,value,status,used_by,used_us,notes,created_us,validity_days,bonus_validity_days)
SELECT id,code,'admin_balance',value,'used',user_id,created_at_us,notes,created_at_us,0,0 FROM admin_balance_adjustments;
CREATE TRIGGER record_balance_panel_entry AFTER INSERT ON admin_balance_adjustments
BEGIN
    INSERT INTO redeem_codes(id,code,type,value,status,used_by,used_us,notes,created_us,validity_days,bonus_validity_days)
    VALUES(NEW.id,NEW.code,'admin_balance',NEW.value,'used',NEW.user_id,NEW.created_at_us,NEW.notes,NEW.created_at_us,0,0);
END;
CREATE INDEX redeem_by_status ON redeem_codes(status,expires_us,id);
CREATE INDEX redeem_by_type ON redeem_codes(type,status,id);
CREATE INDEX redeem_by_owner_time ON redeem_codes(used_by,used_us DESC,id DESC);
