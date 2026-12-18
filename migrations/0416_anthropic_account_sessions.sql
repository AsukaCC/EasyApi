-- Match the upstream account-wide key TTL, refreshed on registration.
CREATE TABLE anthropic_session_buckets (
    account_id TEXT PRIMARY KEY REFERENCES upstream_accounts(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX anthropic_session_cleanup ON anthropic_session_buckets(expires_at);

-- Pending rows belong to an admitted call. Multiple simultaneous requests from
-- one session share one capacity slot, but can be released independently.
CREATE TABLE anthropic_account_sessions (
    account_id TEXT NOT NULL REFERENCES anthropic_session_buckets(account_id) ON DELETE CASCADE,
    session_tag BLOB NOT NULL CHECK(length(session_tag)=32),
    receipt_id TEXT UNIQUE REFERENCES message_calls(id) ON DELETE CASCADE,
    last_seen INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX anthropic_served_session ON anthropic_account_sessions(account_id,session_tag)
    WHERE receipt_id IS NULL;
CREATE INDEX anthropic_session_activity ON anthropic_account_sessions(account_id,last_seen,session_tag);
CREATE VIEW active_anthropic_session_activity AS
SELECT s.account_id,s.session_tag,s.last_seen FROM anthropic_account_sessions s
JOIN anthropic_session_buckets b ON b.account_id=s.account_id WHERE b.expires_at>unixepoch();

-- A partial stream with a verifiable meter was also served. Settlement replay
-- must never refresh the idle timer. Preserve the original registration time.
CREATE TRIGGER anthropic_session_served AFTER UPDATE OF state ON message_calls
WHEN OLD.state='sending' AND NEW.state='metered'
    AND EXISTS(SELECT 1 FROM anthropic_account_sessions WHERE receipt_id=NEW.id)
BEGIN
    INSERT INTO anthropic_account_sessions(account_id,session_tag,last_seen)
        SELECT s.account_id,s.session_tag,s.last_seen FROM anthropic_account_sessions s
        JOIN anthropic_session_buckets b ON b.account_id=s.account_id
        WHERE s.receipt_id=NEW.id AND b.expires_at>unixepoch()
        ON CONFLICT(account_id,session_tag) WHERE receipt_id IS NULL DO UPDATE
        SET last_seen=excluded.last_seen
        WHERE excluded.last_seen>=anthropic_account_sessions.last_seen;
    DELETE FROM anthropic_account_sessions WHERE receipt_id=NEW.id;
END;
