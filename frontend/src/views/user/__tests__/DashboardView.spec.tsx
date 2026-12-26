import type { ReactNode } from 'react'
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import DashboardView from '../DashboardView'

const api = vi.hoisted(() => ({
  list: vi.fn(), getDashboardStats: vi.fn(), getDashboardSnapshotV2: vi.fn(), getDashboardTrend: vi.fn(),
  chart: vi.fn(), select: vi.fn(), refreshUser: vi.fn(),
}))
vi.mock('@/api', () => ({ usageAPI: api, keysAPI: api }))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => ({ user: {}, refreshUser: api.refreshUser }) }))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/components/user/dashboard/UserDashboardDynamicRateOffer', () => ({ default: () => null }))
vi.mock('@/components/common/Select', () => ({ default: api.select }))
vi.mock('@/components/charts/d3/D3LineChart', () => ({ default: api.chart }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))

const alpha = { model: 'alpha', requests: 4, total_tokens: 48, actual_cost: 0.003 }
const beta = { model: 'beta', requests: 2, total_tokens: 100, actual_cost: 1 }
const point = (day: string, row: typeof alpha) => ({ date: day, ...row })
const all = { requests: 6, total_tokens: 148, actual_cost: 1.003, model: '' }
const dashboard = () => render(<DashboardView />)
const lastChart = () => api.chart.mock.calls.at(-1)?.[0].data.datasets[0].data
const filter = (label: string) => api.select.mock.calls.map(args => args[0]).filter(props => props.ariaLabel === label).at(-1)
const selectKey = (value: string | null) => act(() => filter('usage.apiKeyFilter').onUpdateModelValue(value))
const click = (name: RegExp) => fireEvent.click(screen.getByRole('button', { name }))

beforeEach(() => {
  vi.resetAllMocks()
  api.select.mockReturnValue(null)
  api.chart.mockReturnValue(null)
  api.refreshUser.mockResolvedValue(undefined)
  api.list.mockResolvedValue({ items: [{ id: 'one', name: 'Work' }, { id: 'two', name: 'Home' }], pages: 1, total: 2 })
  api.getDashboardStats.mockResolvedValue(null)
  api.getDashboardSnapshotV2.mockImplementation(async params => ({
    trend: [point(params.end_date, all)], models: [alpha, beta],
  }))
  api.getDashboardTrend.mockImplementation(async params => ({
    trend: [point(params.start_date, params.model === 'alpha' ? alpha : beta)],
  }))
})
afterEach(cleanup)

it('refreshes the dashboard in place without rendering navigation shortcuts', async () => {
  const { container } = dashboard()
  await screen.findByText('alpha')
  expect(container.querySelector('nav, a, [role="link"]')).toBeNull()
  click(/common.refresh/)
  await waitFor(() => expect(api.getDashboardSnapshotV2).toHaveBeenCalledTimes(2))
  expect(api.getDashboardStats).toHaveBeenCalledTimes(2)
  expect(api.list).toHaveBeenCalledTimes(2)
})

it('combines key and model, fills missing days and changes metrics without re-fetching', async () => {
  dashboard()
  await screen.findByText('alpha')
  expect(lastChart()).toEqual([0, 0, 0, 0, 0, 0, 6])
  selectKey('one')
  await screen.findByText('alpha')
  click(/alpha/)
  await waitFor(() => expect(lastChart()).toEqual([4, 0, 0, 0, 0, 0, 0]))
  expect(api.getDashboardTrend).toHaveBeenCalledWith(expect.objectContaining({ api_key_id: 'one', model: 'alpha', granularity: 'day' }))
  expect(filter('dashboard.model').options).toHaveLength(3)
  click(/dashboard.tokens/)
  expect(lastChart()[0]).toBe(48)
  click(/apiKeyUsage.chartCost/)
  expect(lastChart()[0]).toBe(0.003)
  expect(screen.getAllByText(/0.00300000/).length).toBeGreaterThan(0)
  click(/alpha/)
  expect(lastChart()[6]).toBe(1.003)
  expect(api.getDashboardTrend).toHaveBeenCalledOnce()
  expect(api.getDashboardSnapshotV2).toHaveBeenCalledTimes(2)
})

it('ignores stale responses and clears a model absent from the new key', async () => {
  let resolve!: (value: unknown) => void
  api.getDashboardTrend.mockImplementationOnce(() => new Promise(done => { resolve = done }))
  dashboard()
  await screen.findByText('alpha')
  click(/alpha/)
  api.getDashboardSnapshotV2.mockImplementationOnce(async params => ({ trend: [point(params.end_date, beta)], models: [beta] }))
  selectKey('two')
  await waitFor(() => expect(lastChart()[6]).toBe(2))
  await act(async () => resolve({ trend: [] }))
  expect(screen.queryByText('alpha')).toBeNull()
  expect(filter('dashboard.model').modelValue).toBeNull()
  expect(lastChart()).toEqual([0, 0, 0, 0, 0, 0, 2])
})

it('distinguishes an unavailable report from a successful empty result and retries', async () => {
  api.getDashboardSnapshotV2.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ trend: [], models: [] })
  dashboard()
  await screen.findByText('usage.failedToLoad')
  click(/common.retry/)
  await screen.findByText('dashboard.apiKeyUsage.noUsageTitle')
  expect(api.chart).not.toHaveBeenCalled()
})

it('uses the model list for the selected key and can select a key beyond the initial list page', async () => {
  api.list.mockResolvedValueOnce({ items: [{ id: 'one', name: 'First' }], total: 2, pages: 2 })
    .mockResolvedValueOnce({ items: [{ id: 'two', name: 'Last' }], total: 2, pages: 2 })
  dashboard()
  await waitFor(() => expect(filter('usage.apiKeyFilter').options).toHaveLength(3))
  expect(api.list).toHaveBeenLastCalledWith(2, 200, expect.objectContaining({ sort_by: 'name' }))
  selectKey('two')
  await screen.findByText('beta')
  act(() => filter('dashboard.model').onUpdateModelValue('beta'))
  await waitFor(() => expect(lastChart()[0]).toEqual(2))
  expect(api.getDashboardTrend).toHaveBeenCalledWith(expect.objectContaining({ model: 'beta', api_key_id: 'two' }))
})
