import type { OpsDashboardOverview, OpsMetricThresholds } from '@/api/admin/ops'

const windows = ['1min', '5min', '30min', '1h'] as const
export type LiveWindow = typeof windows[number]

export function liveWindows(range: string): readonly LiveWindow[] {
  if (range === '5m') return windows.slice(0, 2)
  if (range === '30m') return windows.slice(0, 3)
  return windows
}

export function healthStatus(stats: OpsDashboardOverview) {
  // The health score covers the selected period, even when the last minute was quiet.
  if (stats.request_count_total <= 0 && stats.request_count_sla <= 0 && stats.error_count_total <= 0) return 'idle'
  const score = stats.health_score
  if (score == null || !Number.isFinite(score)) return 'unknown'
  if (score >= 90) return 'healthy'
  return score >= 60 ? 'warning' : 'critical'
}

export function metricTone(name: keyof OpsMetricThresholds, value: number | null, limits?: OpsMetricThresholds) {
  const threshold = limits?.[name]
  if (value == null) return 'text-muted-foreground'
  if (threshold == null) return 'text-foreground'
  if (name === 'sla_percent_min') {
    if (value < threshold) return 'text-destructive'
    if (value < threshold + 0.1) return 'text-(--color-text-warning)'
  } else {
    if (value >= threshold) return 'text-destructive'
    if (value >= threshold * 0.8) return 'text-(--color-text-warning)'
  }
  return 'text-(--color-text-success)'
}

type Diagnosis = {
  key: string
  severity: 'critical' | 'warning' | 'info'
  params?: Record<string, string>
}

// Keep the operational diagnosis separate from the configurable metric colors.
export function diagnose(stats: OpsDashboardOverview): Diagnosis[] {
  const findings: Diagnosis[] = []
  const sm = stats.system_metrics
  if (sm?.db_ok === false) findings.push({ key: 'dbDown', severity: 'critical' })
  const resource = (name: string, usage: number, warn: number) => {
    if (usage <= warn) return
    const critical = usage > 90
    findings.push({ key: name + (critical ? 'Critical' : 'High'), severity: critical ? 'critical' : 'warning',
      params: { usage: usage.toFixed(1) } })
  }
  resource('cpu', sm?.cpu_usage_percent ?? 0, 80)
  resource('memory', sm?.memory_usage_percent ?? 0, 85)
  if (healthStatus(stats) === 'idle') {
    return findings.length ? findings : [{ key: 'idle', severity: 'info' }]
  }
  const ttft = stats.ttft?.p99_ms
  if (ttft != null && ttft > 500) {
    findings.push({ key: 'ttftHigh', severity: 'warning', params: { ttft: ttft.toFixed(0) } })
  }
  const rate = (value: number, warn: number, critical: number, highKey: string, warnKey: string) => {
    if (value <= warn) return
    findings.push({ key: value > critical ? highKey : warnKey, severity: value > critical ? 'critical' : 'warning',
      params: { rate: value.toFixed(2) } })
  }
  rate((stats.upstream_error_rate ?? 0) * 100, 2, 5, 'upstreamCritical', 'upstreamHigh')
  rate((stats.error_rate ?? 0) * 100, 0.5, 3, 'errorHigh', 'errorElevated')
  const sla = stats.sla * 100
  if (stats.request_count_sla > 0 && sla < 98) {
    findings.push({ key: sla < 90 ? 'slaCritical' : 'slaLow', severity: sla < 90 ? 'critical' : 'warning',
      params: { sla: sla.toFixed(2) } })
  }
  const score = stats.health_score
  if (score != null && score < 90) {
    findings.push({ key: score < 60 ? 'healthCritical' : 'healthLow', severity: score < 60 ? 'critical' : 'warning',
      params: { score: String(score) } })
  }
  return findings.length ? findings : [{ key: 'healthy', severity: 'info' }]
}
