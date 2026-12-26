import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { TooltipProvider } from '@asukacc/liquid-sc/tooltip'
import { afterEach, expect, it, vi } from 'vitest'
import type { ComponentProps } from 'react'
import zh from '@/i18n/locales/zh/admin/ops'
import en from '@/i18n/locales/en/admin/ops'
import OpsSystemResources from '../OpsSystemResources'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
afterEach(cleanup)

const timestamp = '2026-12-24T12:00:00Z'
const snapshot = {
  id: 'sample', created_at: timestamp, window_minutes: 1,
  cpu_usage_percent: 24.5, memory_usage_percent: 37.5, memory_used_mb: 1536, memory_total_mb: 4096,
  db_ok: true, db_max_open_conns: 12, db_conn_active: 3, db_conn_idle: 2,
  concurrency_queue_depth: 7,
  // Older API responses can still contain unrelated resource counters.
  redis_ok: false, redis_conn_total: 4321, goroutine_count: 17567,
}

function show(props: Partial<ComponentProps<typeof OpsSystemResources>> = {}) {
  const onOpenJobs = vi.fn()
  render(
    <TooltipProvider>
      <OpsSystemResources metrics={snapshot} jobs={[]} onOpenJobs={onOpenJobs} {...props} />
    </TooltipProvider>,
  )
  return { panel: screen.getByTestId('system-resources'), onOpenJobs }
}

it('keeps the queue independent of obsolete counters and computes SQLite pool usage', () => {
  const { panel } = show()
  expect(panel.querySelectorAll('dt')).toHaveLength(5)
  expect(panel.textContent).not.toMatch(/redis|goroutine|17567|4321/i)
  for (const value of ['24.5%', '37.5%', '25%', '3 / 12', '1.5 GB / 4 GB']) {
    expect(panel.textContent).toContain(value)
  }
  const queue = screen.getByText('admin.ops.queue').parentElement!
  expect(within(queue).getByText('7')).toBeTruthy()
  expect(queue.textContent).toContain('admin.ops.collectedAt')
})

it.each([[1, 3, '25%'], [0, 4, '0%'], [4, 0, '100%']] as const)(
  'counts %i active connections and excludes %i idle connections from pool pressure',
  (active, idle, expected) => {
    const { panel } = show({
      metrics: { ...snapshot, db_conn_active: active, db_conn_idle: idle, db_max_open_conns: 4 },
    })
    expect(within(panel).getByText(expected)).toBeTruthy()
    expect(panel.textContent).toContain('admin.ops.idle ' + idle)
  },
)

it('leaves the ratio unknown if the pool limit is unavailable', () => {
  const { panel } = show({ metrics: { ...snapshot, db_max_open_conns: 0 } })
  expect(panel.textContent).not.toMatch(/Infinity|NaN/)
  expect(panel.textContent).toContain('admin.ops.active 3 / —')
  expect(within(panel).getByText('admin.ops.ok')).toBeTruthy()
})

it('distinguishes missing samples from measured zeroes', () => {
  const { panel } = show({ metrics: null })
  expect(within(panel).getAllByText('—')).toHaveLength(4)
  expect(panel.textContent).not.toContain('0%')
  expect(panel.textContent).not.toContain('admin.ops.collectedAt')
  expect(panel.textContent).toContain('admin.ops.noData')
})

it('keeps database failures, failed jobs and their details visible', () => {
  const { panel, onOpenJobs } = show({
    metrics: { ...snapshot, db_ok: false, concurrency_queue_depth: 0 },
    jobs: [{ job_name: 'rollup', updated_at: timestamp, last_error_at: timestamp }],
  })
  expect(panel.textContent).toContain('admin.ops.diagnosis.dbDown')
  expect(panel.textContent).toContain('common.warning 1')
  expect(within(panel).getByText('0')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'admin.ops.requestDetails.details' }))
  expect(onOpenJobs).toHaveBeenCalledOnce()
})

it('retains all readings without interactive controls in fullscreen mode', () => {
  const { panel } = show({ fullscreen: true })
  expect(panel.querySelectorAll('dt')).toHaveLength(5)
  expect(within(panel).getByText('7')).toBeTruthy()
  expect(within(panel).queryByRole('button')).toBeNull()
})

it.each([zh, en])('keeps the resource labels and diagnostics current in both languages', ({ ops }) => {
  expect(ops.db).toBe('SQLite')
  expect(ops.tooltips.queue).toBeTruthy()
  expect(JSON.stringify(ops)).not.toMatch(/redis|goroutine|协程/i)
})
