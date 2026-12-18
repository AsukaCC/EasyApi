-- A candidate account still requires its own sign-in before binding.
ALTER TABLE pending_email_registrations ADD COLUMN existing_account TEXT
    CHECK(existing_account IS NULL OR (json_valid(existing_account) AND json_type(existing_account)='object'));
