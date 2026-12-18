CREATE TABLE smtp_settings (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    host TEXT NOT NULL DEFAULT '',
    port INTEGER NOT NULL DEFAULT 587,
    username TEXT NOT NULL DEFAULT '',
    from_email TEXT NOT NULL DEFAULT '',
    from_name TEXT NOT NULL DEFAULT '',
    use_tls INTEGER NOT NULL DEFAULT 0 CHECK(use_tls IN (0,1)),
    password_envelope BLOB CHECK(length(password_envelope)>=40)
) STRICT;
INSERT INTO smtp_settings(singleton) VALUES(1);
