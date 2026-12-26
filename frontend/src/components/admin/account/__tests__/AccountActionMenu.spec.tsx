import { useState, type ReactNode } from 'react'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Account } from '@/types'
import AccountActionMenu from '../AccountActionMenu'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/components/account/OpenAIQuotaResetCell', () => ({
  default: ({ slots }: { slots: { 'pre-actions': () => ReactNode } }) => slots['pre-actions'](),
}))
afterEach(cleanup)

function setup(overrides: Partial<Account> = {}) {
  const account = { id: 'sample', platform: 'openai', type: 'oauth', status: 'active', ...overrides } as Account
  const actions = {
    onQueryUsage: vi.fn(), onAccountUpdated: vi.fn(), onReauth: vi.fn(), onRefreshToken: vi.fn(),
    onRecoverState: vi.fn(), onResetQuota: vi.fn(), onSetPrivacy: vi.fn(),
  }
  function Row() {
    const [open, setOpen] = useState(false)
    return <AccountActionMenu account={account} open={open} onOpenChange={setOpen} queryingUsage={false} {...actions} />
  }
  render(<Row />)
  const openMenu = async () => {
    fireEvent.click(screen.getByRole('button', { name: 'common.more' }))
    return within(await screen.findByRole('dialog'))
  }
  return { account, actions, openMenu }
}

describe('account actions', () => {
  it('keeps usage results inline and closes when starting a credential action', async () => {
    const { account, actions, openMenu } = setup()
    const menu = await openMenu()
    fireEvent.click(menu.getByRole('button', { name: 'admin.accounts.usageWindow.activeQuery' }))
    expect(actions.onQueryUsage.mock.calls).toEqual([[account]])
    fireEvent.click(menu.getByRole('button', { name: 'admin.accounts.reAuthorize' }))
    expect(actions.onReauth.mock.calls).toEqual([[account]])
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('does not expose parent credentials or privacy settings on linked accounts', async () => {
    const { openMenu } = setup({ parent_account_id: 'parent' })
    const menu = await openMenu()
    expect(menu.getAllByRole('button').map(item => item.textContent)).toEqual(['admin.accounts.usageWindow.activeQuery'])
  })

  it('hides the trigger on an API key with no applicable actions', () => {
    setup({ type: 'apikey' })
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('retains recovery and quota actions when applicable', async () => {
    const { account, actions, openMenu } = setup({ type: 'apikey', status: 'error', quota_limit: 100 })
    const menu = await openMenu()
    expect(menu.getAllByRole('button').map(item => item.textContent))
      .toEqual(['admin.accounts.recoverState', 'admin.accounts.resetQuota'])
    fireEvent.click(menu.getByRole('button', { name: 'admin.accounts.resetQuota' }))
    expect(actions.onResetQuota.mock.calls).toEqual([[account]])
  })
})
