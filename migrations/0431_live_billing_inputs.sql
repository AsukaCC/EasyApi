-- Financial evidence must survive expiry of the short-lived control mapping.
CREATE TABLE legacy_live_billing_inputs (
    source_id TEXT NOT NULL,
    call_hash BLOB NOT NULL CHECK(length(call_hash)=32),
    key_id TEXT NOT NULL,
    source_account_id TEXT NOT NULL,
    request_tag BLOB NOT NULL CHECK(length(request_tag)=32),
    receipt_state TEXT NOT NULL CHECK(receipt_state IN ('none_observed','observed','unknown')),
    envelope BLOB NOT NULL CHECK(length(envelope)>40),
    PRIMARY KEY(source_id,call_hash)
) STRICT, WITHOUT ROWID;

CREATE INDEX legacy_live_billing_account ON legacy_live_billing_inputs(source_id,source_account_id);
CREATE INDEX legacy_live_billing_key ON legacy_live_billing_inputs(key_id,request_tag);
