CREATE TABLE affiliate_reward_backfill_runs (
    id TEXT PRIMARY KEY,
    status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','running','completed','failed')),
    preview_token TEXT NOT NULL,
    inviter_points TEXT NOT NULL DEFAULT '0.00000000',
    inviter_validity_days INTEGER NOT NULL DEFAULT 90 CHECK(inviter_validity_days BETWEEN 1 AND 3650),
    invitee_points TEXT NOT NULL DEFAULT '0.00000000',
    invitee_validity_days INTEGER NOT NULL DEFAULT 90 CHECK(invitee_validity_days BETWEEN 1 AND 3650),
    eligible_relations INTEGER NOT NULL DEFAULT 0,
    processed_relations INTEGER NOT NULL DEFAULT 0,
    inviter_grants INTEGER NOT NULL DEFAULT 0,
    invitee_grants INTEGER NOT NULL DEFAULT 0,
    inviter_points_granted TEXT NOT NULL DEFAULT '0.00000000',
    invitee_points_granted TEXT NOT NULL DEFAULT '0.00000000',
    error_message TEXT NOT NULL DEFAULT '',
    created_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_us INTEGER NOT NULL,
    started_us INTEGER,
    completed_us INTEGER,
    updated_us INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX affiliate_reward_backfill_active ON affiliate_reward_backfill_runs((1))
    WHERE status IN ('pending','running');
