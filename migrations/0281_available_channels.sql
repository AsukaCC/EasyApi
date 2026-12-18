CREATE TABLE available_channel_settings (
    name TEXT PRIMARY KEY CHECK(name IN ('available_channels_enabled','available_channels_user_visible')),
    value TEXT NOT NULL
) STRICT;
