CREATE TABLE ops_alert_rules (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),1,8) || '-' ||
        substr(printf('%012x',cast(unixepoch('subsec')*1000 as integer)),9,4) || '-7' ||
        substr(lower(hex(randomblob(2))),2) || '-8' || substr(lower(hex(randomblob(2))),2) ||
        '-' || lower(hex(randomblob(6)))
    ),
    name TEXT NOT NULL UNIQUE CHECK(length(name)<=128),
    description TEXT,
    enabled INTEGER NOT NULL,
    severity TEXT NOT NULL,
    metric_type TEXT NOT NULL,
    operator TEXT NOT NULL,
    threshold REAL NOT NULL,
    window_minutes INTEGER NOT NULL,
    sustained_minutes INTEGER NOT NULL,
    cooldown_minutes INTEGER NOT NULL,
    notify_email INTEGER NOT NULL,
    filters TEXT CHECK(filters IS NULL OR json_valid(filters)),
    last_triggered_us INTEGER,
    created_us INTEGER NOT NULL DEFAULT (cast(unixepoch('subsec')*1000000 as integer)),
    updated_us INTEGER NOT NULL DEFAULT (cast(unixepoch('subsec')*1000000 as integer))
) STRICT;

-- Initial rules from EasySub2api migration 033.
INSERT INTO ops_alert_rules
(name,description,enabled,metric_type,operator,threshold,window_minutes,sustained_minutes,severity,notify_email,cooldown_minutes)
VALUES
('错误率过高', '当错误率超过 5% 且持续 5 分钟时触发告警', true, 'error_rate', '>', 5.0, 5, 5, 'P1', true, 20),
('成功率过低', '当成功率低于 95% 且持续 5 分钟时触发告警（服务可用性下降）', true, 'success_rate', '<', 95.0, 5, 5, 'P0', true, 15),
('P99延迟过高', '当 P99 延迟超过 3000ms 且持续 10 分钟时触发告警', true, 'p99_latency_ms', '>', 3000.0, 5, 10, 'P2', true, 30),
('P95延迟过高', '当 P95 延迟超过 2000ms 且持续 10 分钟时触发告警', true, 'p95_latency_ms', '>', 2000.0, 5, 10, 'P2', true, 30),
('CPU使用率过高', '当 CPU 使用率超过 85% 且持续 10 分钟时触发告警', true, 'cpu_usage_percent', '>', 85.0, 5, 10, 'P2', true, 30),
('内存使用率过高', '当内存使用率超过 90% 且持续 10 分钟时触发告警（可能导致 OOM）', true, 'memory_usage_percent', '>', 90.0, 5, 10, 'P1', true, 20),
('并发队列积压', '当并发队列深度超过 100 且持续 5 分钟时触发告警（系统处理能力不足）', true, 'concurrency_queue_depth', '>', 100.0, 5, 5, 'P1', true, 20),
('错误率极高', '当错误率超过 20% 且持续 1 分钟时触发告警（服务严重异常）', true, 'error_rate', '>', 20.0, 1, 1, 'P0', true, 15);

-- Keep a durable marker even if the administrator removes every rule.
CREATE TABLE ops_alert_rule_origin (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    pristine INTEGER NOT NULL
) STRICT;
INSERT INTO ops_alert_rule_origin VALUES(1,1);
CREATE TRIGGER ops_alert_rules_after_insert AFTER INSERT ON ops_alert_rules
WHEN (SELECT pristine FROM ops_alert_rule_origin WHERE singleton=1)=1
BEGIN
    UPDATE ops_alert_rule_origin SET pristine=0 WHERE singleton=1;
END;
CREATE TRIGGER ops_alert_rules_after_update AFTER UPDATE ON ops_alert_rules
WHEN (SELECT pristine FROM ops_alert_rule_origin WHERE singleton=1)=1
BEGIN
    UPDATE ops_alert_rule_origin SET pristine=0 WHERE singleton=1;
END;
CREATE TRIGGER ops_alert_rules_after_delete AFTER DELETE ON ops_alert_rules
WHEN (SELECT pristine FROM ops_alert_rule_origin WHERE singleton=1)=1
BEGIN
    UPDATE ops_alert_rule_origin SET pristine=0 WHERE singleton=1;
END;
