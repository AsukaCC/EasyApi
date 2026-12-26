-- Profile images have no active or imported representation after this migration.
DROP TABLE user_avatars;
ALTER TABLE profile_identity_sources DROP COLUMN avatar_url_hash;
UPDATE email_oauth_identities
SET metadata=json_remove(metadata, '$.avatar', '$.avatar_url', '$.avatarUrl', '$.suggested_avatar_url',
    '$.picture', '$.headimgurl');
-- Outstanding authorization and registration challenges must restart under the new policy.
DELETE FROM pending_email_registrations;
DELETE FROM totp_logins WHERE oauth_context IS NOT NULL;
DROP TABLE wechat_oauth_pending;
DELETE FROM dingtalk_profile_sync;

-- Keep the encrypted, read-only legacy migration archive for reconciliation only.
DROP TABLE passkey_login_challenges;
DROP TABLE passkey_registrations;
DROP TABLE passkey_management;
DROP TABLE legacy_passkey_login_state;
DROP TABLE passkey_credentials;
DROP TABLE passkey_handles;
ALTER TABLE panel_settings DROP COLUMN passkey_enabled;
ALTER TABLE panel_settings DROP COLUMN totp_enabled;

-- Browser-bound, single-use Google link requests. No access tokens or raw state are stored.
CREATE TABLE google_link_requests (
    state_hash BLOB PRIMARY KEY CHECK(length(state_hash)=32),
    browser_hash BLOB NOT NULL CHECK(length(browser_hash)=32),
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    sid TEXT NOT NULL REFERENCES auth_sessions(sid) ON DELETE CASCADE,
    token_version INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    UNIQUE(sid)
) STRICT;
CREATE INDEX google_link_expiry ON google_link_requests(expires_at);
