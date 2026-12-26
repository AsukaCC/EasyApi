import { cleanup, render, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import DataTable from '../DataTable'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))

const key = 'test-column-widths'

afterEach(() => {
  cleanup()
  localStorage.removeItem(key)
  vi.unstubAllGlobals()
})

it('lets action controls outgrow a saved narrow column without changing other column widths', async () => {
  vi.stubGlobal('matchMedia', () => ({
    matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn(),
  }))
  localStorage.setItem(key, JSON.stringify({ name: 180, actions: 72 }))
  const { container } = render(
    <DataTable columns={[{ key: 'name', label: 'Name' }, { key: 'actions', label: 'Actions' }]}
      columnWidthStorageKey={key} data={[{ id: 'sample', name: 'Sample' }]}
      slots={{ 'cell-actions': () => <span>Actions</span> }} />,
  )
  await waitFor(() => expect(container.querySelector('td')?.style.width).toBe('180px'))
  for (const tag of ['col', 'th', 'td']) {
    const [name, actions] = container.querySelectorAll<HTMLElement>(tag)
    expect(name.style.maxWidth).toBe('180px')
    expect(actions.style.minWidth).toBe('72px')
    expect(actions.style.maxWidth).toBe('')
  }
})

it.each(['custom', 'built-in'] as const)('pins the %s checkbox and name together in both header and body', async (mode) => {
  vi.stubGlobal('matchMedia', () => ({
    matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn(),
  }))
  const columns = [
    ...(mode === 'custom' ? [{ key: 'select', label: '' }] : []),
    { key: 'name', label: 'Name' },
    { key: 'protocol', label: 'Protocol' },
  ]
  const { container } = render(
    <DataTable selectable={mode === 'built-in'} columns={columns}
      data={[{ id: 'sample', name: 'Sample', protocol: 'https' }]} />,
  )
  await waitFor(() => expect(container.querySelector('[data-field="name"]')).toBeTruthy())
  for (const tag of ['th', 'td']) {
    const [selection, name, protocol] = container.querySelectorAll<HTMLElement>(tag)
    expect(selection.classList.contains('sticky-col-left-first')).toBe(true)
    expect(name.classList.contains('sticky-col-left-second')).toBe(true)
    expect(protocol.classList.contains('sticky-col')).toBe(false)
    if (mode === 'custom') expect(selection.style.width).toBe('var(--data-table-select-width)')
    else expect(selection.classList.contains('data-table__selection-cell')).toBe(true)
  }
})
