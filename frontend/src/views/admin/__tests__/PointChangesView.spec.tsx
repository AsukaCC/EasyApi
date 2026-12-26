import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, expect, it, vi } from 'vitest'
import type { PointChange } from '@/api/admin/pointChanges'
import PointChangesView from '../PointChangesView'

const { list, route } = vi.hoisted(() => ({
  list: vi.fn(),
  route: { path: '/admin/users/point-changes', query: { user_id: 'selected-user-id' } },
}))
vi.mock('@/api/admin/pointChanges', () => ({ listPointChanges: list }))
vi.mock('@/router/navigation', () => ({ useRoute: () => route, useRouter: () => ({}) }))
vi.mock('@/components/layout/AppLayout', () => ({ default: ({ children }: { children: ReactNode }) => children }))
vi.mock('@/i18n', () => ({
  useI18n: () => ({ t: (key: string) => key, locale: { value: 'zh' } }),
  getLocale: () => 'zh',
}))

const entry: PointChange = {
  id: 'ledger-entry', transaction_id: 'transaction-id', user_id: route.query.user_id,
  username: 'Example', email: 'example@example.test', point_type: 'recharge',
  action: 'adjust', source_type: 'admin_adjustment', source_id: '00000000-0000-4000-8000-000000000001',
  notes: '  账单核对后调整  ', amount: -5, frozen_amount: 0, balance_before: 115, balance_after: 110,
  created_at: '2026-12-20T08:44:16Z',
}

function mount(desktop: boolean, items: PointChange[]) {
  vi.stubGlobal('matchMedia', () => ({ matches: desktop, addEventListener: vi.fn(), removeEventListener: vi.fn() }))
  list.mockResolvedValueOnce({ items, total: items.length, page: 1, page_size: 20 })
  return render(<PointChangesView />)
}

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  list.mockReset()
})

it.each([true, false])('shows notes and the business source without exposing ledger IDs (desktop=%s)', async desktop => {
  const { container } = mount(desktop, [
    entry,
    { ...entry, id: 'other-entry', source_id: 'admin-wallet:internal-reference', notes: '  ' },
    { ...entry, id: 'imported-entry', notes: entry.source_id },
  ])
  await screen.findByText(entry.notes.trim())
  const rows = container.querySelectorAll(desktop ? 'tbody tr' : '.data-table__mobile-card')
  expect(rows).toHaveLength(3)
  expect(rows[0].textContent).toContain('admin.users.pointChanges.sources.admin_adjustment')
  expect(rows[0].textContent).toContain('-5')
  expect(screen.getAllByText('admin.users.notes').length).toBeGreaterThan(0)
  expect(screen.getAllByText('—')).toHaveLength(2)
  for (const id of [entry.source_id, entry.transaction_id, entry.user_id, 'admin-wallet:internal-reference']) {
    expect(container.textContent).not.toContain(id)
    expect(screen.queryByTitle(id)).toBeNull()
  }
})

it('keeps the user filter private when it has no results and retains the known name after a search', async () => {
  const { container } = mount(true, [])
  expect(container.textContent).not.toContain(entry.user_id)
  await waitFor(() => expect(list).toHaveBeenCalledWith(expect.objectContaining({ user_id: entry.user_id })))
  const submit = () => fireEvent.click(screen.getByRole('button', { name: 'common.search' }))
  list.mockResolvedValueOnce({ items: [entry], total: 1, page: 1, page_size: 20 })
  submit()
  await screen.findByText(entry.notes.trim())
  list.mockResolvedValueOnce({ items: [], total: 0, page: 1, page_size: 20 })
  submit()
  await waitFor(() => expect(screen.queryByText(entry.notes.trim())).toBeNull())
  expect(container.textContent).toContain(entry.email)
  expect(container.textContent).not.toContain(entry.user_id)
})
