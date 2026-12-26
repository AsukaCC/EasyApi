import type { ReactNode } from 'react'
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import DashboardView from '../DashboardView'

const api = vi.hoisted(() => ({
  getSnapshotV2: vi.fn(), getUserUsageTrend: vi.fn(), getUserSpendingRanking: vi.fn(),
  breakdown: vi.fn(), datePicker: vi.fn(), select: vi.fn(), chart: vi.fn(), push: vi.fn(),
}))
vi.mock('@/api/admin', () => ({ adminAPI: { dashboard: api } }))
vi.mock('@/api/admin/dashboard', () => ({ getUserBreakdown: api.breakdown }))
vi.mock('@/router/navigation', () => ({ useRouter: () => ({ push: api.push }) }))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/components/common/DateRangePicker', () => ({ default: api.datePicker }))
vi.mock('@/components/common/Select', () => ({ default: api.select }))
vi.mock('@/components/charts/d3/D3LineChart', () => ({ default: api.chart }))
vi.mock('@/composables/useThemeColors', () => ({ useThemeColors: () => ({ value: { dark: false } }) }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))

const stats = {
  total_api_keys: 40, active_api_keys: 28, total_accounts: 13, normal_accounts: 10, error_accounts: 3,
  total_users: 137, today_new_users: 7, average_duration_ms: 1250, active_users: 39, rpm: 5, tpm: 400,
  today_input_tokens: 100, today_output_tokens: 50, today_cache_creation_tokens: 6, today_cache_read_tokens: 44,
  today_requests: 12, today_tokens: 200, today_actual_cost: 0.003, today_cost: 0.123, today_account_cost: 0.025,
  total_input_tokens: 200, total_output_tokens: 100, total_cache_creation_tokens: 12, total_cache_read_tokens: 88,
  total_requests: 24, total_tokens: 400, total_actual_cost: 2, total_cost: 1.25, total_account_cost: 0.05,
}
const alpha = { model: 'alpha', total_tokens: 150, requests: 9, actual_cost: 1.5 }
const beta = { model: 'beta', total_tokens: 50, requests: 3, actual_cost: 0.5 }
const rank = { user_id: 'u1', username: 'guest', requests: 12, tokens: 200, actual_cost: 2 }
const range = { startDate: '2026-12-19', endDate: '2026-12-25', preset: '7days' }
const click = (name: RegExp) => fireEvent.click(screen.getByRole('button', { name }))
const changeRange = () => act(() => api.datePicker.mock.calls.at(-1)?.[0].onChange(range))
const renderHome = () => render(<DashboardView />)
const userCharts = () => api.chart.mock.calls.map(call => call[0]).filter(p => p.ariaLabel.includes('recentUsage'))

beforeEach(() => {
  vi.resetAllMocks()
  api.select.mockReturnValue(null)
  api.chart.mockReturnValue(null)
  api.datePicker.mockReturnValue(null)
  api.getSnapshotV2.mockResolvedValue({ stats, models: [beta, alpha], trend: [] })
  api.getUserSpendingRanking.mockResolvedValue({ ranking: [rank], total_actual_cost: 5 })
  api.getUserUsageTrend.mockResolvedValue({ trend: [] })
  api.breakdown.mockResolvedValue({ users: [] })
})
afterEach(cleanup)

it('renders the shared overview with one snapshot and keeps points separate from both USD amounts', async () => {
  const { container } = renderHome()
  await screen.findByText('alpha')
  expect(container.querySelectorAll('.home-stats > *')).toHaveLength(4)
  expect(container.querySelectorAll('.home-tokens > *')).toHaveLength(2)
  expect(screen.getByText('1.25s')).toBeTruthy()
  expect(screen.getByText(/0.00300000/)).toBeTruthy()
  expect(screen.getByText('0.123')).toBeTruthy()
  expect(screen.getByText('0.025')).toBeTruthy()
  expect(api.getSnapshotV2).toHaveBeenCalledOnce()
  expect(api.getSnapshotV2).toHaveBeenCalledWith(expect.objectContaining({
    include_stats: true, include_trend: true, include_model_stats: true, granularity: 'hour',
  }))
  expect(screen.getByRole('button', { name: /alpha/ }).textContent).toContain('75.0%')
})

it('keeps the latest report on date and granularity changes and links the ranked user to those dates', async () => {
  renderHome()
  await screen.findByText('alpha')
  let finish!: (result: unknown) => void
  api.getSnapshotV2.mockImplementationOnce(() => new Promise(done => { finish = done }))
  changeRange()
  expect(api.getSnapshotV2).toHaveBeenLastCalledWith(expect.objectContaining({
    start_date: range.startDate, end_date: range.endDate, include_stats: false, granularity: 'day',
  }))
  const select = api.select.mock.calls.at(-1)?.[0]
  act(() => {
    select.onUpdateModelValue('hour')
    select.onChange('hour')
  })
  await screen.findByText('alpha')
  expect(api.getSnapshotV2).toHaveBeenLastCalledWith(expect.objectContaining({ granularity: 'hour' }))
  await act(async () => finish({ models: [] }))
  expect(screen.getByText('alpha')).toBeTruthy()
  click(/viewSpendingRanking/)
  expect(screen.getByRole('button', { name: /spendingRankingOther/ }).hasAttribute('disabled')).toBe(true)
  click(/guest/)
  expect(api.push).toHaveBeenCalledWith({
    path: '/admin/gateway/traffic',
    query: { tab: 'analysis', view: 'records', scope: 'regular', user_id: rank.user_id,
      start_date: range.startDate, end_date: range.endDate },
  })
})

it('discards late model details and closes the breakdown on date change', async () => {
  let finish!: (result: unknown) => void
  const user = { ...alpha, user_id: 'member', email: 'member@example.invalid' }
  api.breakdown.mockImplementationOnce(() => new Promise(done => { finish = done }))
    .mockResolvedValueOnce({ users: [user] })
  renderHome()
  await screen.findByText('alpha')
  click(/alpha/)
  click(/beta/)
  await screen.findByText(user.email)
  await act(async () => finish({ users: [] }))
  expect(screen.getByText(user.email)).toBeTruthy()
  changeRange()
  await screen.findByText('alpha')
  expect(screen.queryByText(user.email)).toBeNull()
  expect(screen.getByRole('button', { name: /beta/ }).getAttribute('aria-expanded')).toBe('false')
})

it('retries failed snapshots and model details, distinguishing failure from no records', async () => {
  api.getSnapshotV2.mockRejectedValueOnce(new Error('offline'))
  api.breakdown.mockRejectedValueOnce(new Error('offline'))
  renderHome()
  await screen.findByRole('alert')
  click(/common.retry/)
  await screen.findByText('alpha')
  click(/alpha/)
  await screen.findByRole('alert')
  click(/common.retry/)
  await waitFor(() => expect(screen.queryByRole('alert')).toBeNull())
  expect(api.breakdown).toHaveBeenCalledTimes(2)
  expect(api.getSnapshotV2).toHaveBeenCalledTimes(2)
})

it('plots all twelve users by id and reloads only the user trend when changing the metric', async () => {
  const trend = Array.from({ length: 12 }, (_, i) => ({
    user_id: 'member-' + i, username: 'shared', date: '2026-12-25 12:00', tokens: i + 1, actual_cost: i + 0.5,
  }))
  api.getUserUsageTrend.mockResolvedValue({ trend })
  renderHome()
  await waitFor(() => expect(userCharts().length).toBeGreaterThanOrEqual(2))
  expect(userCharts().slice(-2).map(p => p.data.datasets.length)).toEqual([6, 6])
  expect(userCharts().at(-1).data.datasets.at(-1).data).toEqual([12])
  click(/metricActualCost/)
  await waitFor(() => expect(userCharts().at(-1).data.datasets.at(-1).data).toEqual([11.5]))
  expect(api.getUserUsageTrend).toHaveBeenLastCalledWith(expect.objectContaining({ metric: 'actual_cost', limit: 12 }))
  expect(api.getSnapshotV2).toHaveBeenCalledOnce()
  expect(api.getUserSpendingRanking).toHaveBeenCalledOnce()
})
