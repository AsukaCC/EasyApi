CREATE TABLE passkey_login_challenges (
    digest BLOB PRIMARY KEY CHECK(length(digest)=32),
    envelope BLOB NOT NULL CHECK(length(envelope)>=40),
    expires INTEGER NOT NULL DEFAULT(unixepoch()+300)
) STRICT, WITHOUT ROWID;
CREATE INDEX passkey_login_expiry ON passkey_login_challenges(expires);
