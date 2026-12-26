import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import RedeemView from '../RedeemView'

const stub = vi.hoisted(() => ({
  getHistoryPage: vi.fn(), redeem: vi.fn(), refreshUser: vi.fn(),
  showSuccess: vi.fn(), showError: vi.fn(), layout: 'desktop',
}))

vi.mock('@/api/redeem', () => ({ redeemAPI: stub }))
vi.mock('@/stores/app', () => ({ useAppStore: () => stub }))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => stub }))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/components/layout/useNavigation', () => ({ useDeviceLayout: () => stub.layout }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))

const row = {
  id: 'entry', type: 'balance', code: 'Sample01-more-characters', value: 3,
  used_at: '2026-01-20T05:40:00Z',
}
function history(page = 1, total = 47) {
  return {
    page, page_size: 20, total, pages: Math.ceil(total / 20),
    items: total ? [{ ...row, code: 'Sample0' + page + '-more-characters' }] : [],
  }
}
const field = () => screen.getByLabelText('redeem.redeemCodeLabel') as HTMLInputElement
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
const submit = (input: string) => {
  fireEvent.change(field(), { target: { value: input } })
  fireEvent.submit(field().form!)
}

beforeEach(() => {
  vi.resetAllMocks()
  vi.stubGlobal('matchMedia', () => ({ matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn() }))
  stub.layout = 'desktop'
  stub.getHistoryPage.mockImplementation(async (page: number) => history(page))
  stub.refreshUser.mockResolvedValue(undefined)
  stub.redeem.mockResolvedValue({})
})

afterEach(() => { cleanup(); vi.unstubAllGlobals() })

it.each(['desktop', 'tablet', 'phone'])('paginates masked codes and retries the failed page on %s', async layout => {
  stub.layout = layout
  render(<RedeemView />)
  await screen.findByText('Sample01…')
  expect(stub.getHistoryPage).toHaveBeenCalledWith(1, 20)
  expect(document.body.innerHTML).not.toContain(row.code)
  if (layout === 'tablet') expect(screen.getByText('Sample01…').closest('td')?.querySelector('time')).toBeTruthy()
  expect(screen.getByText('47')).toBeTruthy()
  stub.getHistoryPage.mockRejectedValueOnce(new Error('offline'))
  click('pagination.next')
  await screen.findByText('redeem.historyFailed')
  expect(screen.queryByText('redeem.historyEmpty')).toBeNull()
  click('common.retry')
  await screen.findByText('Sample02…')
  expect(stub.getHistoryPage.mock.calls.slice(-2)).toEqual([[2, 20], [2, 20]])
})

it('shows an empty list without a paginator and ignores blank submissions', async () => {
  stub.getHistoryPage.mockResolvedValue(history(1, 0))
  render(<RedeemView />)
  await screen.findByText('redeem.historyEmpty')
  expect(screen.queryByRole('button', { name: 'pagination.next' })).toBeNull()
  submit('   ')
  expect(stub.redeem).not.toHaveBeenCalled()
})

it('rejects duplicate submissions and refreshes the first page even if the profile refresh fails', async () => {
  let complete!: () => void
  stub.redeem.mockImplementation(() => new Promise<void>(resolve => { complete = resolve }))
  stub.refreshUser.mockRejectedValue(new Error('offline'))
  render(<RedeemView />)
  await screen.findByText('Sample01…')
  click('pagination.next')
  await screen.findByText('Sample02…')
  submit('  MixedCASE-fixture  ')
  fireEvent.submit(field().form!)
  expect(stub.redeem.mock.calls).toEqual([['MixedCASE-fixture']])
  expect(field().disabled).toBe(true)
  await act(async () => complete())
  await screen.findByText('Sample01…')
  expect(field().value).toBe('')
  expect(stub.showSuccess).toHaveBeenCalledWith('redeem.codeRedeemSuccess')
  expect(stub.showError.mock.calls).toEqual([['redeem.profileFailed']])
})

it('keeps the input after a rejected code and does not expose raw service errors', async () => {
  stub.redeem.mockRejectedValue({ reason: 'REDEEM_CODE_USED', message: 'server detail' })
  render(<RedeemView />)
  await screen.findByText('Sample01…')
  submit('MixedCase-fixture')
  await waitFor(() => expect(stub.showError).toHaveBeenCalledWith('redeem.used'))
  expect(field().value).toBe('MixedCase-fixture')
  expect(stub.showSuccess).not.toHaveBeenCalled()
  expect(stub.refreshUser).not.toHaveBeenCalled()
  expect(stub.getHistoryPage).toHaveBeenCalledOnce()
})

it('ignores a late page response after a successful redemption', async () => {
  let finish!: (value: ReturnType<typeof history>) => void
  render(<RedeemView />)
  await screen.findByText('Sample01…')
  stub.getHistoryPage.mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
  click('pagination.next')
  submit('new-fixture')
  await waitFor(() => expect(stub.getHistoryPage).toHaveBeenCalledTimes(3))
  await act(async () => finish(history(2)))
  expect(screen.getByText('Sample01…')).toBeTruthy()
  expect(screen.queryByText('Sample02…')).toBeNull()
})

it('shows negative and small point values and keeps historical subscription groups', async () => {
  stub.layout = 'phone'
  stub.getHistoryPage.mockResolvedValue({
    ...history(1, 3),
    items: [
      { ...row, value: -2 },
      { ...row, id: 'tiny', value: 0.000001 },
      { ...row, id: 'old', type: 'subscription', group: { name: 'Past group' }, validity_days: 3 },
    ],
  })
  render(<RedeemView />)
  await screen.findByText('-2.00 积分')
  expect(screen.getByText('+0.00000100 积分')).toBeTruthy()
  expect(screen.getByText('Past group')).toBeTruthy()
  expect(screen.queryByRole('button', { name: 'pagination.next' })).toBeNull()
})
