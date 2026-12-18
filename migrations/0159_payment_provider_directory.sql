CREATE TABLE payment_provider_directory (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1) REFERENCES legacy_payment_config(singleton),
    source_id TEXT NOT NULL,
    envelope BLOB NOT NULL
) STRICT;
