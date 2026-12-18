ALTER TABLE pending_email_registrations ADD COLUMN consumed_at INTEGER;
ALTER TABLE users ADD COLUMN signup_source TEXT;
