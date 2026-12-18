-- NULL means the candidate predates capture, an empty blob means the source
-- had no protection fields, and a nonempty blob contains the sealed snapshot.
ALTER TABLE legacy_account_kinds ADD COLUMN protection_snapshot BLOB
    CHECK (protection_snapshot IS NULL OR length(protection_snapshot)=0 OR length(protection_snapshot)>40);
