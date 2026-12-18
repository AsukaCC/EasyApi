-- Only new audited creations enqueue work. Never replay a policy against imported users.
ALTER TABLE user_creation_policy ADD COLUMN subscriptions TEXT NOT NULL DEFAULT '[]'
    CHECK(json_valid(subscriptions) AND json_type(subscriptions)='array');
CREATE VIEW effective_user_creation_policy AS
SELECT p.default_balance,p.subscriptions FROM user_creation_policy p JOIN installation i USING(singleton)
WHERE i.native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest)
UNION ALL
SELECT c.default_balance,c.subscriptions FROM legacy_user_creation_defaults c JOIN installation i USING(singleton)
JOIN legacy_usage_manifest u USING(singleton,source_id) JOIN legacy_email_identity_manifest e USING(singleton,source_id)
WHERE i.native_dispatch=0 AND c.default_balance IS NOT NULL AND c.subscriptions IS NOT NULL;

CREATE TABLE default_subscription_jobs (
    user_id TEXT NOT NULL REFERENCES user_creation_audit(user_id), ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    group_id TEXT NOT NULL, validity_days INTEGER NOT NULL CHECK(validity_days BETWEEN 1 AND 36500),
    outcome TEXT CHECK(outcome IN ('direct','reused','pending','platform_pending','inactive_group','missing_group',
        'standard_group','missing_platform','source_used','missing_user','write_rejected')),
    PRIMARY KEY(user_id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE INDEX default_grants_unfinished ON default_subscription_jobs(user_id,ordinal) WHERE outcome IS NULL;

CREATE TABLE pending_subscriptions (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id), group_id TEXT NOT NULL REFERENCES groups(id),
    platform TEXT NOT NULL, validity_days INTEGER NOT NULL CHECK(validity_days>0), source_type TEXT NOT NULL, source_id TEXT NOT NULL DEFAULT '',
    blocked_by TEXT REFERENCES user_subscriptions(id) ON DELETE SET NULL, expected_activation_us INTEGER,
    status TEXT NOT NULL CHECK(status IN ('PENDING','ACTIVATED','CANCELLED')), activated_subscription_id TEXT REFERENCES user_subscriptions(id) ON DELETE SET NULL,
    activation_mode TEXT NOT NULL DEFAULT '', forfeited_subscription_ids TEXT CHECK(json_valid(forfeited_subscription_ids)), activated_at_us INTEGER, cancelled_at_us INTEGER,
    last_error TEXT NOT NULL DEFAULT '', assigned_by TEXT REFERENCES users(id), notes TEXT NOT NULL DEFAULT '',
    reset_card_count INTEGER NOT NULL DEFAULT 0, reset_card_validity_days INTEGER NOT NULL DEFAULT 30,
    created_at_us INTEGER NOT NULL, updated_at_us INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX subscription_pending_platform ON pending_subscriptions(user_id,platform) WHERE status='PENDING';
CREATE UNIQUE INDEX subscription_grant_source ON pending_subscriptions(source_type,source_id) WHERE source_id<>'';
CREATE INDEX subscription_pending_due ON pending_subscriptions(expected_activation_us,id) WHERE status='PENDING';
