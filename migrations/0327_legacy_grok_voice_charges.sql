-- PostgreSQL keys can outlive a deleted personal key or its usage log.
CREATE TABLE legacy_grok_voice_charges (
    key_id TEXT NOT NULL,
    request_tag BLOB NOT NULL CHECK(length(request_tag)=32),
    mode TEXT NOT NULL CHECK(mode IN ('http','realtime')),
    has_usage INTEGER NOT NULL CHECK(has_usage IN (0,1)),
    has_live_debit INTEGER NOT NULL CHECK(has_live_debit IN (0,1)),
    has_archived_debit INTEGER NOT NULL CHECK(has_archived_debit IN (0,1)),
    fingerprint_tag BLOB,
    CHECK(has_usage OR has_live_debit OR has_archived_debit),
    CHECK(CASE WHEN has_live_debit OR has_archived_debit THEN length(fingerprint_tag) IS 32
               ELSE fingerprint_tag IS NULL END),
    PRIMARY KEY(key_id,request_tag)
) STRICT, WITHOUT ROWID;

-- Admission and late provider IDs must respect the same imported identity.
CREATE TRIGGER message_call_imported_voice_insert BEFORE INSERT ON message_calls
WHEN EXISTS(SELECT 1 FROM legacy_grok_voice_charges
            WHERE key_id=NEW.key_id AND request_tag=NEW.request_tag)
BEGIN SELECT RAISE(ABORT,'historical voice billing identity already recorded'); END;
CREATE TRIGGER message_call_imported_voice_update BEFORE UPDATE OF key_id,request_tag ON message_calls
WHEN EXISTS(SELECT 1 FROM legacy_grok_voice_charges
            WHERE key_id=NEW.key_id AND request_tag=NEW.request_tag)
BEGIN SELECT RAISE(ABORT,'historical voice billing identity already recorded'); END;

CREATE TRIGGER imported_voice_overlaps_native BEFORE INSERT ON legacy_grok_voice_charges
WHEN EXISTS(SELECT 1 FROM message_calls WHERE key_id=NEW.key_id AND request_tag=NEW.request_tag)
BEGIN SELECT RAISE(ABORT,'voice billing identity already present in native receipts'); END;
