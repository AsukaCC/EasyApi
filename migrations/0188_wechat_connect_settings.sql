CREATE TABLE wechat_connect_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    envelope BLOB NOT NULL
) STRICT;
