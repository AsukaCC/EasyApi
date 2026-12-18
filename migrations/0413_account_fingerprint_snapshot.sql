-- NULL identifies an older candidate. An empty blob records confirmed absence.
ALTER TABLE legacy_account_kinds ADD COLUMN fingerprint_snapshot BLOB
    CHECK (fingerprint_snapshot IS NULL OR length(fingerprint_snapshot)=0 OR length(fingerprint_snapshot)>40);
