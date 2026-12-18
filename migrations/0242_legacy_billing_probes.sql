CREATE TABLE legacy_account_billing_probes (
    account_id TEXT PRIMARY KEY REFERENCES legacy_account_creation_times(account_id),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_billing_probe_settings (
    name TEXT PRIMARY KEY CHECK(name='upstream_billing_probe_settings'),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
