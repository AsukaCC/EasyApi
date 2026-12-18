CREATE TABLE notify_email_codes (
    address_key BLOB PRIMARY KEY, code_mac BLOB NOT NULL, issued_us INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0
) STRICT, WITHOUT ROWID;
CREATE INDEX notify_email_codes_issued ON notify_email_codes(issued_us);
CREATE TABLE notify_email_sends (
    address_key BLOB PRIMARY KEY, owner TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token TEXT NOT NULL, until_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX notify_email_sends_owner ON notify_email_sends(owner);
CREATE INDEX notify_email_sends_expiry ON notify_email_sends(until_us);
CREATE TABLE notify_email_user_rates (
    owner TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE, sends INTEGER NOT NULL, until_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX notify_email_rates_expiry ON notify_email_user_rates(until_us);
