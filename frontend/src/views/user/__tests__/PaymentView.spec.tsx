import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import PaymentView from '../PaymentView'

const stub = vi.hoisted(() => ({
  fetchPublicSettings: vi.fn(), getCheckoutInfo: vi.fn(), createOrder: vi.fn(),
  user: { username: 'Member' }, showError: vi.fn(),
  route: { path: '/purchase', query: {} as Record<string, string> }, replace: vi.fn(),
}))
vi.mock('@/api/payment', () => ({ paymentAPI: stub }))
vi.mock('@/stores', () => ({ useAppStore: () => stub }))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => stub }))
vi.mock('@/stores/payment', () => ({ usePaymentStore: () => stub }))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/components/payment/PaymentStatusPanel', () => ({ default: () => 'paying' }))
vi.mock('@/router/navigation', () => ({
  useRouter: () => stub, useRoute: () => stub.route,
  RouterLink: ({ to, children }: { to: string; children: ReactNode }) => <a href={to}>{children}</a>,
}))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key, locale: 'zh' }), getLocale: () => 'zh' }))

const card = { currency: 'CNY', available: true, single_min: 1, single_max: 100 }
const ready = {
  balance_disabled: false, methods: { stripe: card },
  wallet: { available_balance: 24, overdraft_amount: 0 }, recharge_fee_rate: 0,
}

beforeEach(() => {
  vi.resetAllMocks()
  stub.route.query = {}
  stub.fetchPublicSettings.mockResolvedValue({ payment_enabled: true })
  stub.getCheckoutInfo.mockResolvedValue({ data: ready })
})
afterEach(cleanup)

async function expectUnavailable() {
  await screen.findByText('payment.notAvailable')
  expect(screen.getByRole('link', { name: 'nav.myOrders' }).getAttribute('href')).toBe('/orders')
  expect(screen.queryByText('payment.wallet.availablePoints')).toBeNull()
  expect(screen.queryByText('payment.rechargeNow')).toBeNull()
  expect(stub.showError).not.toHaveBeenCalled()
  expect(stub.createOrder).not.toHaveBeenCalled()
}

it('skips checkout and pending payment actions when the site has no channels', async () => {
  stub.fetchPublicSettings.mockResolvedValue({ payment_enabled: false })
  stub.route.query = { wechat_resume: '1', openid: 'fixture', amount: '8' }
  render(<PaymentView />)
  await expectUnavailable()
  expect(stub.getCheckoutInfo).not.toHaveBeenCalled()
  expect(stub.replace).toHaveBeenCalledWith({ path: '/purchase', query: {} })
})

it.each([
  ['disabled balance', { balance_disabled: true }],
  ['no channels', { methods: {} }],
  ['no CNY', { methods: { stripe: { ...card, currency: 'USD' } } }],
  ['all channels unavailable', { methods: { stripe: { ...card, available: false } } }],
] as const)('does not start a payment for %s', async (_name, changes) => {
  stub.getCheckoutInfo.mockResolvedValue({ data: { ...ready, ...changes } })
  render(<PaymentView />)
  await expectUnavailable()
})

it('handles a channel removed after login and picks up a new one on refresh', async () => {
  stub.getCheckoutInfo.mockRejectedValueOnce({ status: 404 })
  render(<PaymentView />)
  await expectUnavailable()
  fireEvent.click(screen.getByRole('button', { name: 'common.refresh' }))
  await screen.findByText('payment.rechargeNow')
  expect(stub.fetchPublicSettings).toHaveBeenLastCalledWith(true)
  expect(stub.createOrder).not.toHaveBeenCalled()
})

it('offers a retry on a checkout service error without presenting a zero balance', async () => {
  stub.getCheckoutInfo.mockRejectedValueOnce({ status: 503 })
  render(<PaymentView />)
  await screen.findByText('payment.checkoutLoadFailed')
  expect(screen.queryByText('payment.notAvailable')).toBeNull()
  expect(screen.queryByText('payment.wallet.availablePoints')).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'common.retry' }))
  await screen.findByText('payment.rechargeNow')
  expect(stub.createOrder).not.toHaveBeenCalled()
})
