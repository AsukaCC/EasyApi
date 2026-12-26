import { cleanup, fireEvent, render, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import AccountRowDetails from '../AccountRowDetails'

const api = vi.hoisted(() => ({
  getStats: vi.fn(),
  getAccountLoginCredentials: vi.fn(),
  update: vi.fn(),
}))
vi.mock('@/api/admin', () => ({ adminAPI: { accounts: api } }))
vi.mock('@/api/admin/accountLogin', () => ({ getAccountLoginCredentials: api.getAccountLoginCredentials }))
vi.mock('@/stores/app', () => ({ useAppStore: () => ({ showError: vi.fn(), showSuccess: vi.fn() }) }))
vi.mock('@/i18n', () => {
  const t = (key: string) => key.split('.').at(-1)
  return { useI18n: () => ({ t }), getLocale: () => 'en', i18n: { global: { t } } }
})

const account = {
  id: 'first', name: 'Account A', type: 'apikey',
  credentials: { base_url: 'https://example.invalid/v1', api_key: 'never-render-this-value' },
  credentials_status: { has_api_key: true },
}
const summary = {
  five_hour: { tokens: 980, requests: 8, cost: 1 },
  seven_day: { tokens: 105076, requests: 11, user_cost: 1.1, cost: 0.80816 },
  today: null,
  total_tokens: 703191, total_requests: 55, total_user_cost: 8.31, total_cost: 5.273288,
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

it('displays four distinct periods, uses current window data and keeps the upstream key masked', async () => {
  api.getStats.mockResolvedValue({ summary })
  const edit = vi.fn()
  const usage = { five_hour: { window_stats: { tokens: 1234, requests: 7, cost: 0.018 } } }
  const view = render(<AccountRowDetails account={account} refreshToken={0} usage={usage} onEdit={edit} />)
  await view.findByRole('group', { name: 'usageStatistics' })
  expect(api.getStats).toHaveBeenCalledWith('first', 30, expect.any(AbortSignal))
  expect(view.container.innerHTML).not.toContain(account.credentials.api_key)
  expect(view.getByText('••••••••••••')).toBeTruthy()
  expect(view.getByText(account.credentials.base_url)).toBeTruthy()
  const period = (name: string) => within(view.getByRole('region', { name }))
  expect(period('fiveHours').getByText('1,234')).toBeTruthy()
  expect(period('fiveHours').getByText('—')).toBeTruthy()
  expect(period('sevenDays').getByText('$0.80816')).toBeTruthy()
  expect(period('sevenDays').getByText('1.10')).toBeTruthy()
  expect(period('todayPeriod').getByText('$0.00')).toBeTruthy()
  expect(period('monthPeriod').getByText('703,191')).toBeTruthy()
  expect(period('monthPeriod').getByText('8.31')).toBeTruthy()
  expect(period('monthPeriod').getByText('$5.273288')).toBeTruthy()
  fireEvent.click(view.getByRole('button', { name: 'edit' }))
  expect(edit).toHaveBeenCalledWith(expect.objectContaining({ id: account.id }))
})

it('allows retry after a failed request and cancels a superseded fetch without stale figures', async () => {
  api.getStats.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ summary })
    .mockImplementationOnce(() => new Promise(() => {}))
  const view = render(<AccountRowDetails account={account} refreshToken={0} />)
  await view.findByRole('alert')
  expect(view.queryByRole('status')).toBeNull()
  fireEvent.click(view.getByRole('button', { name: 'retry' }))
  await view.findByText('703,191')
  view.rerender(<AccountRowDetails account={{ ...account, id: 'second' }} refreshToken={0} />)
  await view.findByRole('status')
  expect(view.queryByText('703,191')).toBeNull()
  const signal = api.getStats.mock.calls.at(-1)?.[2]
  expect(signal.aborted).toBe(false)
  view.unmount()
  expect(signal.aborted).toBe(true)
})

it('preserves inherited OAuth access and does not load or edit parent credentials', async () => {
  api.getStats.mockResolvedValue({ summary })
  const child = { id: 'child', name: 'Child', type: 'oauth', parent_account_id: 'parent', parent_email: 'parent@example.invalid' }
  const view = render(<AccountRowDetails account={child} refreshToken={0} />)
  await view.findByText('703,191')
  expect(view.getByText(/inherited/).textContent).toContain(child.parent_email)
  expect(view.queryByRole('button', { name: 'edit' })).toBeNull()
  expect(api.getAccountLoginCredentials).not.toHaveBeenCalled()
})

it('lets administrators edit and cancel the login details of a standalone OAuth account', async () => {
  api.getStats.mockResolvedValue({ summary })
  api.getAccountLoginCredentials.mockResolvedValue({ login_username: 'operator' })
  const oauth = {
    id: 'oauth', name: 'Account', type: 'oauth', credentials_status: { has_login_username: true },
  }
  const view = render(<AccountRowDetails account={oauth} refreshToken={0} />)
  const input = await view.findByDisplayValue('operator')
  fireEvent.input(input, { target: { value: 'new name' } })
  fireEvent.click(await view.findByRole('button', { name: 'cancel' }))
  await view.findByDisplayValue('operator')
  expect(api.update).not.toHaveBeenCalled()
  fireEvent.input(input, { target: { value: 'revised' } })
  fireEvent.click(await view.findByRole('button', { name: 'save' }))
  await waitFor(() => expect(api.update).toHaveBeenCalledWith('oauth', { credentials: { login_username: 'revised' } }))
})
