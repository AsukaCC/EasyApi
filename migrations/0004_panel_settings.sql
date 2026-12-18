CREATE TABLE panel_settings (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    site_name TEXT NOT NULL DEFAULT 'EasySub2api',
    site_subtitle TEXT NOT NULL DEFAULT 'Subscription to API Conversion Platform',
    backend_mode_enabled INTEGER NOT NULL DEFAULT 0 CHECK(backend_mode_enabled IN (0,1)),
    usage_guide_enabled INTEGER NOT NULL DEFAULT 0 CHECK(usage_guide_enabled IN (0,1)),
    usage_guide_content_md TEXT CHECK(length(CAST(usage_guide_content_md AS BLOB))<=1048576),
    guide_updated_at TEXT
) STRICT;
INSERT INTO panel_settings(singleton) VALUES(1);

-- Do not retain a copy of the administrator-authored content in the audit log.
CREATE TABLE settings_changes (
    id INTEGER PRIMARY KEY,
    actor_user_id TEXT NOT NULL,
    changed_fields TEXT NOT NULL CHECK(json_valid(changed_fields)),
    occurred_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
