import type { ReactNode } from 'react'
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import RiskControlView from '../RiskControlView'

const unbanUser = vi.hoisted(() => vi.fn())
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/i18n', async importOriginal => ({
  ...await importOriginal<typeof import('@/i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}))
vi.mock('@/stores/app', () => ({ useAppStore: () => ({ showSuccess: vi.fn(), showError: vi.fn() }) }))
vi.mock('@/api/admin', () => ({
  adminAPI: {
    groups: { getAll: async () => [] },
    proxies: { getAll: async () => [] },
    riskControl: {
      getConfig: async () => ({}),
      getStatus: async () => ({}),
      listLogs: async () => ({
        items: [
          { id: 'a', user_id: 'one', auto_banned: true, user_status: 'disabled' },
          { id: 'b', user_id: 'one', auto_banned: true, user_status: 'disabled' },
          { id: 'c', user_id: 'two', auto_banned: true, user_status: 'active' },
          { id: 'd', user_id: 'three', auto_banned: false, user_status: 'disabled' },
          { id: 'e', user_id: null, auto_banned: true, user_status: 'disabled' },
        ],
        total: 5, page: 1, page_size: 20, pages: 1,
      }),
      unbanUser,
    },
  },
}))

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  unbanUser.mockReset()
})

it.each([true, false])('keeps unban in the final action area and updates all matching rows (desktop=%s)', async desktop => {
  vi.stubGlobal('matchMedia', () => ({ matches: desktop, addEventListener: vi.fn(), removeEventListener: vi.fn() }))
  unbanUser.mockResolvedValue({ user_id: 'one', status: 'active' })
  render(<RiskControlView />)
  const name = 'admin.riskControl.unbanUser'
  const actions = await screen.findAllByRole('button', { name })
  expect(actions).toHaveLength(2)
  if (desktop) {
    const headers = screen.getAllByRole('columnheader')
    expect(headers.at(-1)?.textContent).toContain('common.actions')
    const row = actions[0].closest('tr')!
    expect(row.lastElementChild?.contains(actions[0])).toBe(true)
    const status = within(row).getByText('admin.riskControl.autoBanned').closest('td')!
    expect(within(status).queryByRole('button')).toBeNull()
  } else {
    expect(actions[0].closest('.data-table__mobile-actions')).not.toBeNull()
  }
  fireEvent.click(actions[0])
  await waitFor(() => expect(screen.queryAllByRole('button', { name: /unbanUser|common.processing/ })).toHaveLength(0))
  expect(unbanUser).toHaveBeenCalledWith('one')
  expect(screen.getAllByText('admin.riskControl.autoBanned')).toHaveLength(4)
})
