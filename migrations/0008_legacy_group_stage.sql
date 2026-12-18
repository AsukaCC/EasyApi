-- Offline records only. These tables are never a source of runtime authorization.
CREATE UNIQUE INDEX legacy_user_stage_owner ON legacy_user_stage(source_id,user_id);
CREATE TABLE legacy_group_stage (
    source_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    envelope BLOB NOT NULL CHECK (length(envelope)>40),
    PRIMARY KEY (source_id,group_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_grant_stage (
    source_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    envelope BLOB NOT NULL CHECK (length(envelope)>40),
    PRIMARY KEY (source_id,user_id,group_id),
    FOREIGN KEY (source_id,user_id) REFERENCES legacy_user_stage(source_id,user_id),
    FOREIGN KEY (source_id,group_id) REFERENCES legacy_group_stage(source_id,group_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE legacy_subscription_stage (
    source_id TEXT NOT NULL,
    subscription_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    assigned_by TEXT,
    envelope BLOB NOT NULL CHECK (length(envelope)>40),
    PRIMARY KEY (source_id,subscription_id),
    FOREIGN KEY (source_id,user_id) REFERENCES legacy_user_stage(source_id,user_id),
    FOREIGN KEY (source_id,group_id) REFERENCES legacy_group_stage(source_id,group_id),
    FOREIGN KEY (source_id,assigned_by) REFERENCES legacy_user_stage(source_id,user_id)
) STRICT, WITHOUT ROWID;
