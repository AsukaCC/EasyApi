-- The control endpoint only needs a digest of the opaque upstream call ID.
CREATE TABLE live_call_identities (
    call_hash BLOB PRIMARY KEY CHECK (length(call_hash)=32),
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    key_id TEXT NOT NULL REFERENCES personal_keys(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    created_ms INTEGER NOT NULL,
    expires_ms INTEGER NOT NULL CHECK (expires_ms>created_ms),
    closed_ms INTEGER CHECK (closed_ms IS NULL OR closed_ms>=created_ms)
) STRICT, WITHOUT ROWID;
-- A published call retains its admission identity and deadline through close.
CREATE TRIGGER live_call_identity_immutable BEFORE UPDATE ON live_call_identities
WHEN NEW.call_hash IS NOT OLD.call_hash OR NEW.user_id IS NOT OLD.user_id
  OR NEW.key_id IS NOT OLD.key_id OR NEW.group_id IS NOT OLD.group_id
  OR NEW.created_ms IS NOT OLD.created_ms OR NEW.expires_ms IS NOT OLD.expires_ms
  OR (OLD.closed_ms IS NOT NULL AND NEW.closed_ms IS NOT OLD.closed_ms)
BEGIN SELECT RAISE(ABORT,'live call identity is immutable'); END;
