-- Keep at most one outstanding staff snapshot per identity. Unbinding cancels queued work.
CREATE TABLE dingtalk_profile_sync (
    identity_id TEXT PRIMARY KEY REFERENCES dingtalk_oauth_identities(identity_id) ON DELETE CASCADE,
    revision TEXT NOT NULL,
    envelope BLOB NOT NULL CHECK(length(envelope)>40)
) STRICT;
CREATE INDEX dingtalk_profile_sync_order ON dingtalk_profile_sync(revision);
