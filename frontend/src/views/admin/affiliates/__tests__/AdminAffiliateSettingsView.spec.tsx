import { cleanup, fireEvent, render, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import AdminAffiliateSettingsView from '../AdminAffiliateSettingsView'
import { formatRuleAmount, validRuleAmount } from '../AffiliateRules'

const stub = vi.hoisted(() => ({
  getSettings: vi.fn(), updateSettings: vi.fn(), listUsers: vi.fn(), updateUserSettings: vi.fn(),
  batchSetRate: vi.fn(), showError: vi.fn(), showSuccess: vi.fn(), refresh: vi.fn(),
}))
vi.mock('@/api/admin/settings', () => ({ getSettings: stub.getSettings, updateSettings: stub.updateSettings }))
vi.mock('@/api/admin/affiliates', () => ({ affiliatesAPI: stub }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))
vi.mock('@/stores', () => ({
  useAppStore: () => ({ showSuccess: stub.showSuccess, showError: stub.showError, fetchPublicSettings: stub.refresh }),
  useAdminSettingsStore: () => ({ fetch: stub.refresh }),
}))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/components/auth/TotpStepUpDialog', () => ({ default: () => null }))

const initial = {
  affiliate_inviter_binding_reward_points: 3,
  affiliate_invitee_binding_reward_points: 2,
  affiliate_rebate_rate: 10,
  affiliate_rebate_per_invitee_cap: 0,
}
const key = 'admin.settings.features.affiliate.'
const custom = { user_id: 'sample', email: 'member@example.test', username: 'Member', aff_code: 'ALPHA',
  aff_code_custom: true, aff_rebate_rate_percent: 15, aff_count: 0 }

beforeEach(() => {
  vi.stubGlobal('matchMedia', () => ({
    matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn(),
  }))
  stub.getSettings.mockResolvedValue(initial)
  stub.updateSettings.mockImplementation(async changes => ({ ...initial, ...changes }))
  stub.listUsers.mockResolvedValue({ items: [custom], total: 1 })
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.resetAllMocks()
})

it('keeps a disabled save button until a rule changes and sends only the current edit', async () => {
  const { findByLabelText, getByRole, queryByRole, container } = render(<AdminAffiliateSettingsView />)
  const field = await findByLabelText(key + 'inviterPoints')
  const save = getByRole('button', { name: 'admin.settings.saveSettings' })
  expect(container.querySelectorAll('form input')).toHaveLength(4)
  expect(queryByRole('switch')).toBeNull()
  expect(save.hasAttribute('disabled')).toBe(true)
  fireEvent.change(field, { target: { value: '0.00000001' } })
  fireEvent.click(save)
  await waitFor(() => expect(stub.updateSettings).toHaveBeenCalledWith({ affiliate_inviter_binding_reward_points: 1e-8 }))
  await waitFor(() => expect(save.hasAttribute('disabled')).toBe(true))
  expect(stub.refresh).toHaveBeenCalledTimes(2)
  expect((field as HTMLInputElement).value).toBe('0.00000001')
})

it('retains input on validation and server errors so an administrator can retry', async () => {
  stub.updateSettings.mockRejectedValueOnce(new Error('offline'))
  const { findByLabelText, getByRole, findByText } = render(<AdminAffiliateSettingsView />)
  const rate = await findByLabelText(key + 'rate') as HTMLInputElement
  const save = getByRole('button', { name: 'admin.settings.saveSettings' })
  fireEvent.change(rate, { target: { value: '105' } })
  fireEvent.click(save)
  await findByText(key + 'invalidRate')
  expect(stub.updateSettings).not.toHaveBeenCalled()
  fireEvent.change(rate, { target: { value: '12.5' } })
  fireEvent.click(save)
  await waitFor(() => expect(stub.showError).toHaveBeenCalledOnce())
  expect(rate.value).toBe('12.5')
  fireEvent.click(save)
  await waitFor(() => expect(stub.showSuccess).toHaveBeenCalledOnce())
  expect(stub.updateSettings).toHaveBeenCalledTimes(2)
})

it('keeps user-specific rules available when the global settings request needs a retry', async () => {
  stub.getSettings.mockRejectedValueOnce(new Error('offline'))
  const { findByText, findByRole, queryByRole, findByLabelText } = render(<AdminAffiliateSettingsView />)
  await findByText('ALPHA')
  const retry = await findByRole('button', { name: 'common.retry' })
  expect(queryByRole('button', { name: 'admin.settings.saveSettings' })).toBeNull()
  fireEvent.click(retry)
  await findByLabelText(key + 'rate')
  expect(stub.getSettings).toHaveBeenCalledTimes(2)
  expect(stub.updateSettings).not.toHaveBeenCalled()
})

it('checks reward and rate boundaries before rounding, including small fractional amounts', () => {
  for (const value of ['', ' ', '10%', '0.000000001', '-1', '1e60', '100.00000001']) {
    expect(validRuleAmount(value, 'rate')).toBe(false)
  }
  for (const value of ['0', '.25', '35.125', '100.00000000']) {
    expect(validRuleAmount(value, 'rate')).toBe(true)
  }
  expect(formatRuleAmount(1e-8)).toBe('0.00000001')
  expect(validRuleAmount(formatRuleAmount(1e-8), 'rate')).toBe(true)
  expect(validRuleAmount('1000000000', 'inviterPoints')).toBe(true)
  expect(validRuleAmount('1000000000.00000001', 'inviteePoints')).toBe(false)
  expect(validRuleAmount('1000000000000', 'cap')).toBe(false)
})
