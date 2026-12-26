import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { TooltipProvider } from '@asukacc/liquid-sc/tooltip'
import { afterEach, expect, it, vi } from 'vitest'
import type { OpsDashboardOverview } from '@/api/admin/ops'
import zh from '@/i18n/locales/zh/admin/ops'
import en from '@/i18n/locales/en/admin/ops'
import OpsPerformance from '../OpsPerformance'
import OpsThroughputTrendChart from '../OpsThroughputTrendChart'
import OpsSwitchRateTrendChart from '../OpsSwitchRateTrendChart'
import { diagnose, healthStatus, liveWindows, metricTone } from '../runtimeMetrics'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))
afterEach(cleanup)

const stats: OpsDashboardOverview = {
  start_time: '2026-12-24T12:00:00Z', end_time: '2026-12-24T12:30:00Z', platform: 'openai',
  health_score: 99, request_count_total: 100, request_count_sla: 100, success_count: 100,
  error_count_total: 0, error_count_sla: 0, business_limited_count: 0,
  token_consumed: 2300, sla: 1, error_rate: 0, upstream_error_rate: 0,
  upstream_error_count_excl_429_529: 0, upstream_429_count: 0, upstream_529_count: 0,
  qps: { current: 0, peak: 5, avg: 2 }, tps: { current: 0, peak: 10, avg: 7 },
  ttft: { p99_ms: 0 }, duration: { p99_ms: 735, p95_ms: 566 },
  output_tps: { p5: 14.9, p10: 21, p50: 83.6, avg: 67.8, sample_count: 92 },
}
const idle: OpsDashboardOverview = {
  ...stats, success_count: 0, request_count_sla: 0, request_count_total: 0, token_consumed: 0,
  sla: 0, duration: {}, ttft: {}, output_tps: { p5: 0, p10: 0, p50: 0, avg: 0, sample_count: 0 },
}

function show(snapshot = stats, fullscreen = false) {
  const onRequests = vi.fn()
  const onErrors = vi.fn()
  render(<TooltipProvider>
    <OpsPerformance stats={snapshot} fullscreen={fullscreen} onRequests={onRequests} onErrors={onErrors} />
  </TooltipProvider>)
  return { onRequests, onErrors }
}

it('keeps the live windows within the supported period presets', () => {
  expect(liveWindows('5m')).toEqual(['1min', '5min'])
  expect(liveWindows('30m')).toEqual(['1min', '5min', '30min'])
  expect(liveWindows('6h')).toEqual(['1min', '5min', '30min', '1h'])
})

it('uses the entire period for the score and does not mistake idle for an outage', () => {
  expect(healthStatus(stats)).toBe('healthy')
  expect(healthStatus({ ...stats, health_score: undefined })).toBe('unknown')
  expect(healthStatus({ ...stats, health_score: 60 })).toBe('warning')
  expect(healthStatus({ ...stats, health_score: 0 })).toBe('critical')
  expect(healthStatus(idle)).toBe('idle')
  expect(diagnose(idle)).toEqual([{ key: 'idle', severity: 'info' }])
  const limited = { ...idle, request_count_total: 1, error_count_total: 1, business_limited_count: 1 }
  expect(diagnose(limited).some(item => item.key.startsWith('sla'))).toBe(false)
})

it('surfaces resource problems even with no traffic', () => {
  const system_metrics = { id: 'snapshot', created_at: stats.end_time, window_minutes: 1, db_ok: false, cpu_usage_percent: 91 }
  expect(diagnose({ ...idle, system_metrics }).map(item => item.key)).toEqual(['dbDown', 'cpuCritical'])
})

it('applies configured thresholds in percent and milliseconds', () => {
  expect(metricTone('sla_percent_min', 98, { sla_percent_min: 99 })).toBe('text-destructive')
  expect(metricTone('request_error_rate_percent_max', 1, { request_error_rate_percent_max: 1 })).toBe('text-destructive')
  expect(metricTone('ttft_p99_ms_max', 850, { ttft_p99_ms_max: 1000 })).toContain('warning')
  expect(metricTone('ttft_p99_ms_max', 0, { ttft_p99_ms_max: 1000 })).toContain('success')
  expect(metricTone('ttft_p99_ms_max', null)).toBe('text-muted-foreground')
})

it('distinguishes measured zero, missing samples and percentiles, then collapses the details', () => {
  show()
  expect(screen.getByText('100.00%')).toBeTruthy()
  expect(screen.getAllByText('0.00%')).toHaveLength(2)
  expect(screen.getByText('0 ms')).toBeTruthy()
  expect(screen.getByTestId('output-tps-avg').textContent).toBe('67.8 tok/s')
  const toggle = screen.getByRole('button', { name: 'admin.ops.runtimeView.performance' })
  expect(toggle.getAttribute('aria-expanded')).toBe('false')
  fireEvent.click(toggle)
  expect(toggle.getAttribute('aria-expanded')).toBe('true')
  expect(screen.getByText('566')).toBeTruthy()
  expect(screen.getByTestId('output-tps-p5').textContent).toBe('14.9')
  expect(screen.getByTestId('output-tps-p10').textContent).toBe('21.0')
  expect(screen.getByTestId('output-tps-p50').textContent).toBe('83.6')
  fireEvent.click(toggle)
  expect(screen.queryByTestId('output-tps-samples')).toBeNull()
})

it('leaves ratios and output speed blank until there are eligible samples', () => {
  show(idle)
  expect(screen.queryByText(/%/)).toBeNull()
  expect(screen.getByTestId('output-tps-avg').textContent).toBe('—')
  fireEvent.click(screen.getByRole('button', { name: 'admin.ops.runtimeView.performance' }))
  expect(screen.getByTestId('output-tps-p5').textContent).toBe('—')
})

it('opens the corresponding drilldown from each metric', () => {
  const { onRequests, onErrors } = show()
  for (const key of ['requests', 'sla', 'errors', 'upstream', 'response', 'ttft']) {
    fireEvent.click(screen.getByRole('button', {
      name: 'admin.ops.runtimeView.' + key + ' · admin.ops.requestDetails.details',
    }))
  }
  expect(onRequests.mock.calls.map(([preset]) => preset)).toEqual([
    { title: 'admin.ops.requestDetails.title' },
    { title: 'admin.ops.requestDetails.title', kind: 'error' },
    { title: 'admin.ops.latencyDuration', sort: 'duration_desc' },
    { title: 'admin.ops.ttftLabel', sort: 'duration_desc' },
  ])
  expect(onErrors.mock.calls).toEqual([['request'], ['upstream']])
})

it('keeps local performance details available without fullscreen drilldowns', () => {
  show(stats, true)
  expect(screen.getAllByRole('button')).toHaveLength(1)
  expect(screen.getByText('735 ms')).toBeTruthy()
  fireEvent.click(screen.getByRole('button'))
  expect(screen.getByTestId('output-tps-samples')).toBeTruthy()
})

it('uses distinct translated empty states for the selected period and the fixed switch window', () => {
  const empty = { points: [], loading: false, fullscreen: true }
  render(<TooltipProvider>
    <OpsThroughputTrendChart {...empty} timeRange="30m" byPlatform={[]} topGroups={[]}
      onSelectGroup={vi.fn()} onSelectPlatform={vi.fn()} onOpenDetails={vi.fn()} />
    <OpsSwitchRateTrendChart {...empty} timeRange="5h" />
  </TooltipProvider>)
  expect(screen.getByText('admin.ops.runtimeView.noRequests')).toBeTruthy()
  expect(screen.getByText('admin.ops.runtimeView.noSwitches')).toBeTruthy()
})

it('keeps the runtime controls translated for both locales', () => {
  expect(Object.keys(zh.ops.runtimeView).sort()).toEqual(Object.keys(en.ops.runtimeView).sort())
  for (const labels of [zh.ops.runtimeView, en.ops.runtimeView]) {
    expect(Object.values(labels).every(value => value.trim().length > 0)).toBe(true)
  }
})
