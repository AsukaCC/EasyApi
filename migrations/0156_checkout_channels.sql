-- Public checkout inputs only. A missing row denotes a pre-0156 candidate.
CREATE TABLE checkout_channel_snapshot (
    singleton INTEGER PRIMARY KEY REFERENCES legacy_payment_config(singleton) CHECK(singleton=1),
    source_id TEXT NOT NULL,
    channels TEXT NOT NULL CHECK(json_valid(channels) AND json_type(channels)='array'),
    alipay_source TEXT NOT NULL,
    wxpay_source TEXT NOT NULL
) STRICT;
