import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { AdminUser } from '@/types'
import UserInviterDialog from '../UserInviterDialog'

const stub = vi.hoisted(() => ({
  lookupInviters: vi.fn(), updateInviter: vi.fn(), showError: vi.fn(), showSuccess: vi.fn(),
}))
vi.mock('@/api/admin/affiliates', () => ({ affiliatesAPI: stub }))
vi.mock('@/stores/app', () => ({ useAppStore: () => stub }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))

const current = { id: 'before', email: 'before@example.test', username: 'Original', archived: false }
const next = { id: 'next', email: 'next@example.test', username: 'New' }
const subject = { id: 'member', email: 'member@example.test', username: 'Member' }
const label = (key: string) => 'admin.affiliates.inviterEditor.' + key

function open(inviter: AdminUser['inviter'] = current) {
  const onRefresh = vi.fn()
  const onClose = vi.fn()
  render(<UserInviterDialog user={{ ...subject, inviter }} onRefresh={onRefresh} onClose={onClose} />)
  return { onRefresh, onClose }
}

async function choose() {
  fireEvent.click(screen.getByLabelText(label('next')))
  const search = await screen.findByLabelText(label('search'))
  fireEvent.change(search, { target: { value: 'next' } })
  const item = await screen.findByRole('option', { name: /next@example.test/ })
  expect(screen.getAllByRole('option')).toHaveLength(1)
  fireEvent.click(item)
  await screen.findByText(label('change'))
}

beforeEach(() => {
  vi.resetAllMocks()
  stub.lookupInviters.mockResolvedValue([current, subject, next])
  stub.updateInviter.mockResolvedValue({ changed: true, inviter_id: next.id })
})
afterEach(cleanup)

it('requires explicit confirmation to unlink and sends both the old ID and null', async () => {
  const { onRefresh } = open()
  expect(screen.getByText(/before@example.test/)).toBeTruthy()
  fireEvent.click(screen.getByText(label('remove')))
  expect(stub.updateInviter).not.toHaveBeenCalled()
  fireEvent.click(screen.getByText('common.cancel'))
  expect(stub.updateInviter).not.toHaveBeenCalled()
  fireEvent.click(screen.getByText(label('remove')))
  fireEvent.click(screen.getByText(label('confirmRemove')))
  await waitFor(() => expect(onRefresh).toHaveBeenCalledOnce())
  expect(stub.updateInviter.mock.calls).toEqual([[subject.id, current.id, null]])
})

it('filters self and the current inviter and changes to the selected user once', async () => {
  const { onRefresh } = open()
  expect((screen.getByText('common.save') as HTMLButtonElement).disabled).toBe(true)
  await choose()
  let release!: () => void
  stub.updateInviter.mockImplementation(() => new Promise<void>(resolve => { release = resolve }))
  fireEvent.click(screen.getByText('common.save'))
  fireEvent.click(await screen.findByText('common.saving'))
  await act(async () => release())
  expect(onRefresh).toHaveBeenCalledOnce()
  expect(stub.updateInviter.mock.calls).toEqual([[subject.id, current.id, next.id]])
})

it('reloads stale rows without retrying or claiming a successful save', async () => {
  const { onRefresh } = open(null)
  expect(screen.queryByText(label('remove'))).toBeNull()
  stub.lookupInviters.mockResolvedValue([next])
  stub.updateInviter.mockRejectedValue({ reason: 'AFFILIATE_INVITER_CHANGED' })
  await choose()
  fireEvent.click(screen.getByText('common.save'))
  await waitFor(() => expect(onRefresh).toHaveBeenCalledOnce())
  expect(stub.updateInviter.mock.calls).toEqual([[subject.id, null, next.id]])
  expect(stub.showError).toHaveBeenCalledWith(label('conflict'))
  expect(stub.showSuccess).not.toHaveBeenCalled()
})

it('allows a different selection after a cycle is rejected', async () => {
  const { onRefresh } = open()
  stub.updateInviter.mockRejectedValue({ reason: 'AFFILIATE_INVITE_CYCLE' })
  await choose()
  fireEvent.click(screen.getByText('common.save'))
  expect((await screen.findByRole('alert')).textContent).toBe(label('cycle'))
  expect(onRefresh).not.toHaveBeenCalled()
  expect((screen.getByText('common.save') as HTMLButtonElement).disabled).toBe(true)
})
