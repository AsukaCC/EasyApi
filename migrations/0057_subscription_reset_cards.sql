-- Actual issued cards. A pending grant's promised quantity must never populate this ledger.
CREATE TABLE subscription_reset_cards (
    id TEXT PRIMARY KEY NOT NULL, subscription_id TEXT NOT NULL REFERENCES user_subscriptions(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, group_id TEXT NOT NULL REFERENCES groups(id),
    status TEXT NOT NULL CHECK(status IN ('available','consumed','expired','revoked')),
    issued_us INTEGER NOT NULL, expires_us INTEGER NOT NULL, consumed_us INTEGER,
    issued_by TEXT REFERENCES users(id) ON DELETE SET NULL, consumed_by TEXT REFERENCES users(id) ON DELETE SET NULL,
    source_type TEXT NOT NULL, source_id TEXT NOT NULL, grant_batch_id TEXT NOT NULL, grant_index INTEGER NOT NULL CHECK(grant_index>=0),
    created_us INTEGER NOT NULL, updated_us INTEGER NOT NULL,
    UNIQUE(source_type,source_id,subscription_id,grant_index), UNIQUE(grant_batch_id,grant_index)
) STRICT;
CREATE INDEX reset_cards_subscription ON subscription_reset_cards(subscription_id,status,expires_us);
CREATE INDEX reset_cards_owner ON subscription_reset_cards(user_id,subscription_id,status,expires_us);
CREATE TABLE legacy_reset_card_manifest (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),source_id TEXT NOT NULL,records INTEGER NOT NULL,
    available INTEGER NOT NULL CHECK(available>=0), consumed INTEGER NOT NULL CHECK(consumed>=0),
    expired INTEGER NOT NULL CHECK(expired>=0), revoked INTEGER NOT NULL CHECK(revoked>=0),
    batches INTEGER NOT NULL CHECK(batches BETWEEN 0 AND records), CHECK(records=available+consumed+expired+revoked)
) STRICT;

-- The opt-out switch is independent of payment_enabled. Upgrades do not attest historical cards.
CREATE VIEW subscription_read_policy AS
SELECT 1 AS enabled,0 AS admin_only,1 AS pending_known,1 AS cards_known FROM installation i
 WHERE i.native_dispatch=1 AND NOT EXISTS(SELECT 1 FROM legacy_usage_manifest) AND NOT EXISTS(SELECT 1 FROM legacy_payment_config)
UNION ALL SELECT lower(trim(coalesce(json_extract(c.settings,'$.subscription_enabled'),''),char(9,10,11,12,13,32,133,160,5760,8192,8193,8194,8195,8196,8197,8198,8199,8200,8201,8202,8232,8233,8239,8287,12288))) NOT IN ('0','off','disabled','false'),
 a.admin_only, p.singleton IS NOT NULL, p.singleton IS NOT NULL AND r.singleton IS NOT NULL FROM certified_payment_config c
 LEFT JOIN legacy_payment_access_policy a USING(singleton,source_id)
 LEFT JOIN legacy_pending_manifest p USING(singleton,source_id)
 LEFT JOIN legacy_reset_card_manifest r USING(singleton,source_id);
