import { cleanup, fireEvent, render, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import AccountProfitView from '../AccountProfitView'

const { listProfit } = vi.hoisted(() => ({ listProfit: vi.fn() }))
vi.mock('@/api/admin', () => ({
  adminAPI: { accounts: { listProfit, listSubscriptionTiers: async () => [] } },
}))
vi.mock('@/i18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
  getLocale: () => 'zh',
}))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/components/admin/account/AccountProfitModal', () => ({
  default: ({ show, account, period }: { show: boolean; account: { id: string } | null; period: string }) =>
    show && <div role="dialog">{account?.id} {period}</div>,
}))

const sample = {
  id: 'sample-id',
  name: 'Sample account',
  platform: 'openai',
  subscription_tier: 'pro',
  quota_7d: { known: true, used_percent: 73, remaining_percent: 27 },
  week: { revenue_points: 3.5, cost_usd: 1.25, tokens: 200 },
}

function mount(desktop: boolean) {
  vi.stubGlobal('matchMedia', () => ({
    matches: desktop, addEventListener: vi.fn(), removeEventListener: vi.fn(),
  }))
  return render(<AccountProfitView />)
}

beforeEach(() => {
  listProfit.mockResolvedValue({ items: [sample], total: 1 })
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  listProfit.mockReset()
})

it('uses the shared account grid and requests descending values first for each sortable field', async () => {
  const { container, findByText, getByRole } = mount(true)
  await findByText(sample.name)
  expect(container.querySelectorAll('.account-list .data-table__table tbody td')).toHaveLength(9)
  expect(listProfit).toHaveBeenCalledOnce()
  const checkSort = async (label: string, field: string, order: 'asc' | 'desc') => {
    const button = getByRole('button', { name: label })
    fireEvent.click(button)
    await waitFor(() => expect(listProfit.mock.lastCall?.[2]).toMatchObject({
      sort_by: field, sort_order: order, period: 'week',
    }))
    expect(button.closest('th')?.getAttribute('aria-sort')).toBe(order === 'desc' ? 'descending' : 'ascending')
  }
  await checkSort('admin.accounts.profit.revenuePoints', 'week_revenue', 'desc')
  await checkSort('admin.accounts.profit.revenuePoints', 'week_revenue', 'asc')
  await checkSort('admin.accounts.profit.quota7d', 'quota_7d_utilization', 'desc')
  await checkSort('admin.accounts.columns.expiresAt', 'expires_at', 'desc')
  expect(listProfit).toHaveBeenCalledTimes(5)
})

it('keeps the account ID, quota, earnings and detail action in the mobile card', async () => {
  const { container, findByText, getByRole } = mount(false)
  await findByText(sample.name)
  const card = container.querySelector('.data-table__mobile-card')
  expect(card?.textContent).toContain(sample.id)
  expect(card?.textContent).toContain('73.0%')
  expect(card?.textContent).toContain('3.50')
  expect(container.querySelector('table')).toBeNull()
  fireEvent.click(getByRole('button', { name: 'admin.accounts.viewProfit' }))
  await waitFor(() => expect(getByRole('dialog').textContent).toBe('sample-id week'))
})

it('distinguishes failed and empty results and allows refreshing either state', async () => {
  listProfit.mockRejectedValueOnce(new Error('Load failed')).mockResolvedValueOnce({ items: [], total: 0 })
  const { findByText, getByRole } = mount(true)
  await findByText('Load failed')
  fireEvent.click(getByRole('button', { name: 'common.refresh' }))
  await findByText('admin.accounts.profit.listEmpty')
  fireEvent.click(getByRole('button', { name: 'common.refresh' }))
  await findByText(sample.name)
  expect(listProfit).toHaveBeenCalledTimes(3)
})
