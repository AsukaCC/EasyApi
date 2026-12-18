CREATE TABLE ops_settings_new (
    name TEXT PRIMARY KEY CHECK(name IN (
        'ops_monitoring_enabled', 'ops_advanced_settings', 'ops_alert_runtime_settings',
        'ops_email_notification_config', 'ops_metric_thresholds',
        'ops_realtime_monitoring_enabled', 'ops_query_mode_default', 'ops_metrics_interval_seconds',
        'ops_runtime_log_config'
    )),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
INSERT INTO ops_settings_new(name,value) SELECT name,value FROM ops_settings;
DROP TABLE ops_settings;
ALTER TABLE ops_settings_new RENAME TO ops_settings;
