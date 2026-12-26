import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeAll, expect, it, vi } from 'vitest'
import { ensureRouteMessages, i18n } from '@/i18n'
import { useListColumns } from '@/composables/useListColumns'
import { ref } from '@/ui/state'
import ColumnPicker from '../ColumnPicker'

beforeAll(async () => {
  i18n.global.locale.value = 'en'
  await ensureRouteMessages('/usage', 'en')
})
afterEach(() => { cleanup(); localStorage.clear() })

it('has an icon-only trigger and a checkbox-only menu with protected columns', async () => {
  const toggle = vi.fn()
  render(<ColumnPicker columns={[{ key: 'name', label: 'Name' }, { key: 'cost', label: 'Cost' }]}
    isVisible={() => true} isFixed={key => key === 'name'} onToggle={toggle} />)
  const trigger = screen.getByRole('button', { name: i18n.global.t('common.columnSettings') })
  expect(trigger.textContent).toBe('')
  expect(trigger.querySelector('svg')).not.toBeNull()
  fireEvent.keyDown(trigger, { key: 'ArrowDown' })
  const pinned = await screen.findByRole('menuitemcheckbox', { name: 'Name' })
  expect(pinned.getAttribute('aria-disabled')).toBe('true')
  expect(screen.queryByRole('menuitem')).toBeNull()
  fireEvent.click(screen.getByRole('menuitemcheckbox', { name: 'Cost' }))
  expect(toggle).toHaveBeenCalledWith('cost')
  expect(screen.getByRole('menu')).toBeTruthy()
})

it('preserves per-table preferences, ignoring corrupt, stale and protected values', async () => {
  const cols = ref(['select', 'name', 'type', 'time', 'actions'])
  const source = () => cols.value.map(key => ({ key, label: key }))
  localStorage.setItem('list-hidden-columns:one', '["select","name","type","actions","retired",3]')
  localStorage.setItem('list-hidden-columns:two', '{')
  const first = useListColumns('one', source, ['type'])
  expect(first.columns.value).toHaveLength(5)
  render(first.picker())
  fireEvent.keyDown(screen.getByRole('button'), { key: 'ArrowDown' })
  const time = await screen.findByRole('menuitemcheckbox', { name: 'time' })
  expect(screen.getAllByRole('menuitemcheckbox')).toHaveLength(1)
  fireEvent.click(time)
  await waitFor(() => expect(time.getAttribute('aria-checked')).toBe('false'))
  expect(first.columns.value.map(col => col.key)).toEqual(['select', 'name', 'type', 'actions'])
  expect(useListColumns('one', source).isVisible('time')).toBe(false)
  expect(useListColumns('two', source).isVisible('time')).toBe(true)
  cols.value = ['time', 'actions']
  expect(first.columns.value).toHaveLength(2)
})
