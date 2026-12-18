CREATE TABLE ops_settings (
    name TEXT PRIMARY KEY CHECK(name IN (
        'ops_monitoring_enabled', 'ops_advanced_settings', 'ops_alert_runtime_settings',
        'ops_email_notification_config', 'ops_metric_thresholds',
        'ops_realtime_monitoring_enabled', 'ops_query_mode_default', 'ops_metrics_interval_seconds'
    )),
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
