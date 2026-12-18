-- Live panel data only. Never promote or grant from the offline staging tables.
CREATE TABLE groups (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    platform TEXT NOT NULL DEFAULT 'anthropic',
    status TEXT NOT NULL DEFAULT 'active',
    is_exclusive INTEGER NOT NULL DEFAULT 0 CHECK(is_exclusive IN (0,1)),
    subscription_type TEXT NOT NULL DEFAULT 'standard' CHECK(subscription_type IN ('standard','subscription')),
    sort_order INTEGER NOT NULL DEFAULT 0,
    rate_units INTEGER NOT NULL DEFAULT 10000 CHECK(rate_units BETWEEN 0 AND 9999999999),
    i18n TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(i18n)),
    config TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(config)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted_at INTEGER
) STRICT;
CREATE UNIQUE INDEX groups_active_name ON groups(name) WHERE deleted_at IS NULL;
CREATE INDEX groups_list ON groups(status,sort_order,id) WHERE deleted_at IS NULL;
CREATE TABLE user_allowed_groups (
    user_id TEXT NOT NULL REFERENCES users(id), group_id TEXT NOT NULL REFERENCES groups(id),
    created_at_us INTEGER NOT NULL DEFAULT (unixepoch()*1000000), PRIMARY KEY(user_id,group_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE user_subscriptions (
    id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL REFERENCES users(id), group_id TEXT NOT NULL REFERENCES groups(id),
    status TEXT NOT NULL DEFAULT 'active', starts_at_us INTEGER NOT NULL, expires_at_us INTEGER NOT NULL,
    daily_usage TEXT NOT NULL DEFAULT '0', weekly_usage TEXT NOT NULL DEFAULT '0', monthly_usage TEXT NOT NULL DEFAULT '0',
    daily_window_start_us INTEGER, weekly_window_start_us INTEGER, monthly_window_start_us INTEGER,
    assigned_by TEXT REFERENCES users(id), assigned_at_us INTEGER, notes TEXT, deleted_at INTEGER,
    created_at_us INTEGER NOT NULL DEFAULT (unixepoch()*1000000), updated_at_us INTEGER NOT NULL DEFAULT (unixepoch()*1000000)
) STRICT;
CREATE UNIQUE INDEX subscription_current ON user_subscriptions(user_id,group_id) WHERE deleted_at IS NULL;

CREATE TABLE user_level_rules (
    id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL,window_days INTEGER NOT NULL CHECK(window_days IN (7,14,30)),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),is_default INTEGER NOT NULL DEFAULT 0 CHECK(is_default IN (0,1) AND is_default<=enabled)
) STRICT;
CREATE UNIQUE INDEX one_default_rule ON user_level_rules(is_default) WHERE is_default=1;
CREATE TABLE user_level_tiers (
    id TEXT PRIMARY KEY NOT NULL,rule_id TEXT NOT NULL REFERENCES user_level_rules(id),name TEXT NOT NULL,
    sort_order INTEGER NOT NULL CHECK(sort_order>=0),min_spend TEXT NOT NULL, multiplier_units INTEGER CHECK(multiplier_units BETWEEN 100 AND 1000000), UNIQUE(rule_id,sort_order)
) STRICT;
CREATE TABLE user_level_assignments (user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),rule_id TEXT NOT NULL REFERENCES user_level_rules(id)) STRICT;

-- Like the upstream fresh-install migrations, create a real editable public group and default tier.
INSERT INTO groups(id,name,description) VALUES ('00000000-0000-7000-8000-000000000001','default','Default group');
INSERT INTO user_level_rules VALUES('00000000-0000-7000-8000-000000000002','Default user level',7,1,1);
INSERT INTO user_level_tiers VALUES('00000000-0000-7000-8000-000000000003','00000000-0000-7000-8000-000000000002','Base',0,'0',10000);
INSERT INTO user_level_assignments SELECT id,'00000000-0000-7000-8000-000000000002' FROM users WHERE deleted_at IS NULL;
CREATE TRIGGER assign_native_level AFTER INSERT ON users WHEN NEW.deleted_at IS NULL BEGIN
    INSERT INTO user_level_assignments VALUES(NEW.id,(SELECT id FROM user_level_rules WHERE is_default=1 AND enabled=1));
END;

-- Usage events are keyed by the originating log, not by a cached user tier.
CREATE TABLE usage_cost_events (id TEXT PRIMARY KEY NOT NULL,user_id TEXT NOT NULL REFERENCES users(id),at_us INTEGER NOT NULL,actual_cost TEXT NOT NULL) STRICT;
CREATE INDEX usage_cost_by_owner_time ON usage_cost_events(user_id,at_us);
CREATE TABLE user_dynamic_rate_usage (
    user_id TEXT NOT NULL REFERENCES users(id),group_id TEXT NOT NULL REFERENCES groups(id), rule_id TEXT NOT NULL,
    window_start TEXT NOT NULL,used_amount TEXT NOT NULL,PRIMARY KEY(user_id,group_id,rule_id,window_start)
) STRICT, WITHOUT ROWID;
