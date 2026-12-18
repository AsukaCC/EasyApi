CREATE TABLE captcha_public_settings (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE captcha_private_settings (
    name TEXT PRIMARY KEY,
    configured INTEGER NOT NULL CHECK(configured IN (0,1)),
    envelope BLOB NOT NULL CHECK(length(envelope)>=40)
) STRICT, WITHOUT ROWID;
