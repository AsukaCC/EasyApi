import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { TooltipProvider } from '@asukacc/liquid-sc/tooltip'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { AdminUser } from '@/types'
import UserRowActions from '../UserRowActions'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
afterEach(cleanup)

function setup(overrides: Partial<AdminUser> = {}) {
  const user = { id: 'sample', role: 'user', status: 'active', ...overrides } as AdminUser
  const actions = {
    onDeposit: vi.fn(), onEdit: vi.fn(), onToggleStatus: vi.fn(), onViewApiKeys: vi.fn(),
    onAllowedGroups: vi.fn(), onInviter: vi.fn(), onWithdraw: vi.fn(), onPlatformQuota: vi.fn(), onBalanceHistory: vi.fn(), onDelete: vi.fn(),
  }
  const parentClick = vi.fn()
  render(
    <TooltipProvider>
      <div onClick={parentClick}>
        <UserRowActions user={user} {...actions} />
      </div>
    </TooltipProvider>,
  )
  const open = async () => {
    fireEvent.click(screen.getByRole('button', { name: 'common.more' }))
    return within(await screen.findByRole('menu'))
  }
  return { user, actions, open, parentClick }
}

describe('user list actions', () => {
  it('puts the only deposit button first and targets its own user without selecting the row', async () => {
    const { user, actions, open, parentClick } = setup()
    const buttons = screen.getAllByRole('button')
    expect(buttons.map(button => button.getAttribute('aria-label') ?? button.textContent))
      .toEqual(['admin.users.deposit', 'common.edit', 'admin.users.disable', 'common.more'])
    fireEvent.click(buttons[0])
    expect(actions.onDeposit.mock.calls).toEqual([[user]])
    expect(parentClick).not.toHaveBeenCalled()
    const menu = await open()
    expect(menu.queryByText('admin.users.deposit')).toBeNull()
    expect(menu.getAllByRole('menuitem').map(item => item.textContent)).toEqual([
      'admin.users.apiKeys', 'admin.users.groups', 'admin.users.withdraw',
      'admin.users.platformQuota.menuItem', 'admin.users.balanceHistory', 'common.delete',
    ])
  })

  it.each([
    { inviter: null },
    { inviter: { id: 'parent', email: 'parent@example.test', username: 'Parent', archived: false } },
  ])('opens the inviter editor only through More for $inviter', async ({ inviter }) => {
    const { actions, open, user } = setup({ inviter })
    const label = 'admin.affiliates.inviterEditor.title'
    expect(screen.queryByText(label)).toBeNull()
    expect(screen.queryByRole('button', { name: label })).toBeNull()
    const menu = await open()
    fireEvent.click(menu.getByRole('menuitem', { name: label }))
    expect(actions.onInviter.mock.calls).toEqual([[user]])
  })

  it.each([
    ['admin.users.apiKeys', 'onViewApiKeys'],
    ['admin.users.groups', 'onAllowedGroups'],
    ['admin.users.withdraw', 'onWithdraw'],
    ['admin.users.platformQuota.menuItem', 'onPlatformQuota'],
    ['admin.users.balanceHistory', 'onBalanceHistory'],
    ['common.delete', 'onDelete'],
  ] as const)('dispatches %s once and closes the menu', async (label, handler) => {
    const { user, actions, open } = setup()
    const menu = await open()
    fireEvent.click(menu.getByRole('menuitem', { name: label }))
    expect(actions[handler].mock.calls).toEqual([[user]])
    expect(actions.onDeposit).not.toHaveBeenCalled()
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
  })

  it('keeps enable available for a disabled user', () => {
    const { user, actions } = setup({ status: 'disabled' })
    fireEvent.click(screen.getByRole('button', { name: 'admin.users.enable' }))
    expect(actions.onToggleStatus.mock.calls).toEqual([[user]])
  })

  it('keeps the admin row protected without leaving an empty separator', async () => {
    const { open } = setup({ role: 'admin' })
    expect(screen.queryByRole('button', { name: 'admin.users.disable' })).toBeNull()
    const menu = await open()
    expect(menu.queryByText('common.delete')).toBeNull()
    expect(menu.getAllByRole('separator')).toHaveLength(1)
  })
})
