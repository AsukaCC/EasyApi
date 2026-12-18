DROP VIEW subscription_expiry_queue;
ALTER TABLE default_subscription_jobs RENAME TO prior_default_subscription_jobs;
CREATE TABLE default_subscription_jobs (
    user_id TEXT NOT NULL REFERENCES users(id), ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    group_id TEXT NOT NULL, validity_days INTEGER NOT NULL CHECK(validity_days BETWEEN 1 AND 36500),
    outcome TEXT CHECK(outcome IN ('direct','reused','pending','platform_pending','inactive_group','missing_group',
        'standard_group','missing_platform','source_used','missing_user','write_rejected')),
    signup INTEGER NOT NULL DEFAULT 0 CHECK(signup IN (0,1)),
    PRIMARY KEY(user_id,ordinal)
) STRICT, WITHOUT ROWID;
INSERT INTO default_subscription_jobs(user_id,ordinal,group_id,validity_days,outcome)
SELECT user_id,ordinal,group_id,validity_days,outcome FROM prior_default_subscription_jobs;
DROP TABLE prior_default_subscription_jobs;
CREATE INDEX default_grants_unfinished ON default_subscription_jobs(user_id,ordinal) WHERE outcome IS NULL;

CREATE VIEW subscription_expiry_queue AS
SELECT p.* FROM pending_subscriptions p WHERE p.status='PENDING' AND (
    EXISTS(SELECT 1 FROM subscription_expiry_verified) OR
    (p.reset_card_count=0 AND EXISTS(
        SELECT 1 FROM default_subscription_jobs j WHERE j.user_id=p.user_id AND j.outcome='pending'
        AND p.group_id=j.group_id COLLATE NOCASE
        AND ((j.signup=0 AND p.source_type='default_subscription' AND p.source_id=j.user_id||':'||j.group_id)
          OR (j.signup=1 AND p.source_type='auth_default' AND p.source_id=j.user_id||':'||j.group_id||':auto assigned by signup defaults')))));
