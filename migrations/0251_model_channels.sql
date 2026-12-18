CREATE TABLE model_channels (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('active','disabled')),
    config TEXT NOT NULL CHECK(json_valid(config) AND json_type(config)='object'),
    created_us INTEGER NOT NULL,
    updated_us INTEGER NOT NULL
) STRICT;
CREATE INDEX model_channels_created ON model_channels(created_us,id);
CREATE TABLE model_channel_groups (
    group_id TEXT PRIMARY KEY REFERENCES groups(id) ON DELETE CASCADE,
    channel_id TEXT NOT NULL REFERENCES model_channels(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX model_channel_groups_by_channel ON model_channel_groups(channel_id,group_id);
