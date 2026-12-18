CREATE INDEX live_open_owner_expiry ON live_call_identities(user_id,expires_ms,key_id)
    WHERE closed_ms IS NULL;
