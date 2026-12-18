CREATE TABLE email_unsubscribe_secret (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT;
