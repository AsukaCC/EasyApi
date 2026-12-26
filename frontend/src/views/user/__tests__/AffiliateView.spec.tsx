import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { reactive } from '@/ui/state'
import AffiliateView from '../AffiliateView'

const stub = vi.hoisted(() => ({
  user: { bonus_balance: 0 },
  getAffiliateDetail: vi.fn(), regenerateAffiliateCode: vi.fn(), bindAffiliateCode: vi.fn(),
  copyToClipboard: vi.fn(), refreshUser: vi.fn(),
  showSuccess: vi.fn(), showError: vi.fn(),
}))
vi.mock('@/api/user', () => ({ default: stub }))
vi.mock('@/stores/app', () => ({ useAppStore: () => stub }))
vi.mock('@/stores/auth', () => ({ useAuthStore: () => stub }))
vi.mock('@/composables/useClipboard', () => ({ useClipboard: () => stub }))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))

const profile = {
  aff_code: 'INVITE2026', can_bind_inviter: true, aff_count: 0, invitees: [],
  code_regeneration_remaining: 1, code_regeneration_limit: 3, code_regeneration_reset_at: '2027-01-01T00:00:00Z',
  aff_quota: 0, aff_history_quota: 0, aff_frozen_quota: 0, effective_rebate_rate_percent: 0,
  invitee_binding_reward_points: 0,
}
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
const inviteLink = (code: string) => window.location.origin + '/register?aff=' + encodeURIComponent(code)
beforeEach(() => {
  vi.resetAllMocks()
  vi.stubGlobal('matchMedia', () => ({ matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn() }))
  stub.user = reactive({ bonus_balance: 0 })
  stub.getAffiliateDetail.mockResolvedValue({ ...profile })
  stub.refreshUser.mockResolvedValue(undefined)
})
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

it('keeps sharing visible without payouts and updates both copy targets after rotation', async () => {
  stub.regenerateAffiliateCode.mockResolvedValue({
    aff_code: 'NEW_CODE', limit: 3, remaining: 0, used: 3, reset_at: profile.code_regeneration_reset_at,
  })
  render(<AffiliateView />)
  await screen.findByText(inviteLink(profile.aff_code))
  expect(screen.queryByText('affiliate.autoCredit')).toBeNull()
  click('affiliate.copyCode')
  click('affiliate.copyLink')
  click('affiliate.regenerate.button')
  await screen.findByText('affiliate.regenerate.confirmButton')
  click('affiliate.regenerate.confirmButton')
  await screen.findByText(inviteLink('NEW_CODE'))
  click('affiliate.copyCode')
  click('affiliate.copyLink')
  expect(stub.copyToClipboard.mock.calls.map(args => args[0])).toEqual([
    profile.aff_code, inviteLink(profile.aff_code), 'NEW_CODE', inviteLink('NEW_CODE'),
  ])
  expect((screen.getByText('affiliate.regenerate.button').closest('button') as HTMLButtonElement).disabled).toBe(true)
})

it('keeps the original share code when the user links another person', async () => {
  stub.bindAffiliateCode.mockResolvedValue({
    detail: { ...profile, can_bind_inviter: false, inviter_id: 'parent' },
    binding: { invitee_reward: { applied: false, points: 0 } },
  })
  render(<AffiliateView />)
  const input = await screen.findByLabelText('affiliate.binding.title')
  fireEvent.change(input, { target: { value: ' other_code ' } })
  click('affiliate.binding.action')
  expect(stub.bindAffiliateCode).not.toHaveBeenCalled()
  await screen.findByText('affiliate.binding.confirmButton')
  click('affiliate.binding.confirmButton')
  await screen.findByText('affiliate.binding.bound')
  expect(stub.bindAffiliateCode.mock.calls).toEqual([['OTHER_CODE']])
  expect(screen.getByText(inviteLink(profile.aff_code))).toBeTruthy()
  expect(screen.queryByLabelText('affiliate.binding.title')).toBeNull()
})

it('recovers a failed read and retains balances from a previously active rebate policy', async () => {
  stub.getAffiliateDetail.mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValueOnce({ ...profile, aff_quota: 5, aff_history_quota: 5 })
  render(<AffiliateView />)
  await screen.findByText('common.retry')
  click('common.retry')
  await screen.findByText('affiliate.pendingCredit')
  expect(screen.queryByText('affiliate.transfer.button')).toBeNull()
  expect(stub.getAffiliateDetail).toHaveBeenCalledTimes(2)
  await waitFor(() => expect(stub.refreshUser).toHaveBeenCalledOnce())
})

it('shows only the rate, frozen and lifetime rebates with automatic credit and no claim action', async () => {
  stub.getAffiliateDetail.mockResolvedValue({
    ...profile, effective_rebate_rate_percent: 10, aff_frozen_quota: 12.5, aff_history_quota: 40,
  })
  render(<AffiliateView />)
  const note = await screen.findByText('affiliate.autoCredit')
  const card = note.parentElement?.parentElement
  expect(Array.from(card!.querySelectorAll('dt'), node => node.textContent)).toEqual([
    'affiliate.stats.rebateRate', 'affiliate.stats.frozenQuota', 'affiliate.stats.totalQuota',
  ])
  expect(card!.querySelector('button')).toBeNull()
  expect(screen.queryByText('affiliate.pendingCredit')).toBeNull()
  expect(stub.refreshUser).toHaveBeenCalledOnce()
})

it('updates the open summary when the session receives an automatic wallet credit', async () => {
  const earned = { ...profile, aff_frozen_quota: 12.5, aff_history_quota: 40 }
  stub.getAffiliateDetail.mockResolvedValueOnce(earned).mockResolvedValue({ ...earned, aff_frozen_quota: 0 })
  render(<AffiliateView />)
  const frozen = (await screen.findByText('affiliate.stats.frozenQuota')).nextElementSibling
  expect(frozen?.textContent).toContain('12.50')
  await act(async () => { stub.user.bonus_balance = 12.5 })
  await waitFor(() => expect(frozen?.textContent).toContain('0.00'))
  expect(stub.getAffiliateDetail).toHaveBeenCalledTimes(2)
  expect(stub.refreshUser).toHaveBeenCalledOnce()
})


it('uses the server count and keeps the current invitee page on a failed navigation or binding', async () => {
  const list = (page: number) => ({
    ...profile,
    invitees: [{ user_id: 'invite-' + page, username: 'Person ' + page, email: 's***@e***.test', total_rebate: 2 }],
    invitees_pagination: { page, page_size: 20, total: 107 },
  })
  stub.getAffiliateDetail.mockResolvedValueOnce(list(1)).mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValueOnce(list(2))
  stub.bindAffiliateCode.mockResolvedValue({
    detail: { ...profile, can_bind_inviter: false, inviter_id: 'parent' },
    binding: { invitee_reward: { applied: false, points: 0 } },
  })
  render(<AffiliateView />)
  await screen.findByText('Person 1')
  expect(stub.getAffiliateDetail).toHaveBeenCalledWith({ page: 1, page_size: 20 })
  expect(screen.getByText('107')).toBeTruthy()
  click('pagination.next')
  await waitFor(() => expect(stub.showError).toHaveBeenCalledOnce())
  expect(screen.getByText('Person 1')).toBeTruthy()
  click('pagination.next')
  await screen.findByText('Person 2')
  expect(stub.getAffiliateDetail).toHaveBeenLastCalledWith({ page: 2, page_size: 20 })
  fireEvent.change(screen.getByLabelText('affiliate.binding.title'), { target: { value: 'other_code' } })
  click('affiliate.binding.action')
  await screen.findByText('affiliate.binding.confirmButton')
  click('affiliate.binding.confirmButton')
  await screen.findByText('affiliate.binding.bound')
  expect(screen.getByText('Person 2')).toBeTruthy()
  expect(screen.getByText('107')).toBeTruthy()
})
