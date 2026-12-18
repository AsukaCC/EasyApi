-- The panel did not admit gateway traffic in v10. Existing native keys start unused.
ALTER TABLE personal_keys ADD COLUMN quota_used TEXT NOT NULL DEFAULT '0';
ALTER TABLE personal_keys ADD COLUMN usage_5h TEXT NOT NULL DEFAULT '0';
ALTER TABLE personal_keys ADD COLUMN usage_1d TEXT NOT NULL DEFAULT '0';
ALTER TABLE personal_keys ADD COLUMN usage_7d TEXT NOT NULL DEFAULT '0';
ALTER TABLE personal_keys ADD COLUMN window_5h_us INTEGER;
ALTER TABLE personal_keys ADD COLUMN window_1d_us INTEGER;
ALTER TABLE personal_keys ADD COLUMN window_7d_us INTEGER;
-- Freeze the original create response before the first edit, without duplicating the credential.
ALTER TABLE key_create_receipts ADD COLUMN original_fields TEXT CHECK(original_fields IS NULL OR (json_valid(original_fields) AND json_type(original_fields,'$.key') IS NULL));
CREATE INDEX key_receipt_key_id ON key_create_receipts(key_id);
