CREATE TABLE pending_email_registrations (
    session_digest BLOB PRIMARY KEY CHECK(length(session_digest)=32),
    browser_digest BLOB NOT NULL CHECK(length(browser_digest)=32),
    provider TEXT NOT NULL CHECK(provider IN ('github','google')),
    subject TEXT NOT NULL,
    email TEXT NOT NULL,
    metadata TEXT NOT NULL CHECK(json_valid(metadata) AND json_type(metadata)='object'),
    redirect TEXT NOT NULL,
    frontend_callback TEXT NOT NULL,
    affiliate TEXT NOT NULL DEFAULT '',
    promo TEXT NOT NULL DEFAULT '',
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX pending_email_expiry ON pending_email_registrations(expires_at);
