import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { LOADING_DELAY_MS } from '@/composables/useLoadingFeedback'
import { translate } from '@/i18n'
import Select, { type SelectOption } from '../Select'

afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

function openSelect() {
  const trigger = screen.getByRole('combobox')
  fireEvent.keyDown(trigger, { key: 'ArrowDown' })
  return trigger
}

function choose(name: string) {
  const item = screen.getByRole('option', { name })
  fireEvent.mouseMove(item)
  fireEvent.click(item)
}

describe('common Select with Liquid controls', () => {
  const options: SelectOption[] = [
    { value: '1', label: 'String' },
    { value: 1, label: 'Number' },
    { value: false, label: 'False' },
    { value: null, label: 'All' },
    { value: '', label: 'Empty' },
  ]

  it.each(options)('preserves $label and sends the original option after the model update', async option => {
    const update = vi.fn()
    const change = vi.fn()
    render(<Select options={options} modelValue={0} onUpdateModelValue={update} onChange={change} />)
    expect(openSelect().dataset.slot).toBe('select-trigger')
    await screen.findByRole('option', { name: option.label })
    choose(option.label)
    expect(update.mock.calls).toEqual([[option.value]])
    expect(change.mock.calls).toEqual([[option.value, option]])
    expect(change.mock.calls[0][1]).toBe(option)
    expect(update.mock.invocationCallOrder[0]).toBeLessThan(change.mock.invocationCallOrder[0])
  })

  it.each([false, true])('uses slots, group labels and custom keys with searchable=%s', async searchable => {
    const rows = [
      { id: 'section', name: 'Section', kind: 'group' },
      { id: 0, name: 'Retired', hidden: true },
      { id: 2, name: 'Locked', disabled: true },
      { id: 3, name: 'Enabled' },
    ]
    const change = vi.fn()
    const props = {
      options: rows, valueKey: 'id', labelKey: 'name', searchable, onChange: change,
      slots: {
        selected: ({ option }: { option: typeof rows[number] }) => <strong>{option.name}</strong>,
        option: ({ option, selected }: { option: typeof rows[number]; selected: boolean }) =>
          <span>{option.name}{selected && ' active'}</span>,
      },
    }
    const view = render(<Select {...props} modelValue={0} />)
    const trigger = openSelect()
    expect(trigger.querySelector('strong')?.textContent).toBe('Retired')
    const locked = await screen.findByRole('option', { name: 'Locked' })
    expect(screen.getByRole('group', { name: 'Section' })).toBeTruthy()
    expect(screen.getAllByRole('option')).toHaveLength(2)
    expect(locked.getAttribute('aria-disabled')).toBe('true')
    fireEvent.click(locked)
    expect(change).not.toHaveBeenCalled()
    view.rerender(<Select {...props} modelValue={3} />)
    choose('Enabled active')
    expect(change.mock.calls).toEqual([[3, rows[3]]])
  })

  it.each([false, true])('keeps the trigger accessible and clears false without opening (searchable=%s)', searchable => {
    const change = vi.fn()
    const update = vi.fn()
    const props = {
      id: 'account', className: 'field', ariaLabel: 'Account', ariaDescribedby: 'hint', error: true,
      options, searchable, clearable: true, onChange: change, onUpdateModelValue: update,
    }
    const view = render(<Select {...props} modelValue={false} />)
    const trigger = screen.getByRole('combobox', { name: 'Account' })
    expect(trigger.id).toBe('account')
    expect(trigger.closest('.field')).not.toBeNull()
    expect(trigger.getAttribute('aria-describedby')).toBe('hint')
    expect(trigger.getAttribute('aria-invalid')).toBe('true')
    expect(trigger.textContent).toContain('False')
    fireEvent.click(screen.getByRole('button', { name: translate('common.clearSelection') }))
    expect(update.mock.calls).toEqual([[null]])
    expect(change.mock.calls).toEqual([[null, null]])
    expect(trigger.getAttribute('aria-expanded')).toBe('false')
    view.rerender(<Select {...props} disabled modelValue={1} />)
    expect(trigger.hasAttribute('disabled')).toBe(true)
    expect(screen.queryByRole('button')).toBeNull()
    view.rerender(<Select {...props} modelValue={undefined} />)
    expect(trigger.textContent).toContain('All')
  })

  it('auto-enables search above five options, filters descriptions and handles empty results and Escape', async () => {
    const rows = [...options, { value: 0, label: 'Zero', description: 'Extra' }]
    const view = render(<Select options={rows} modelValue={10} placeholder="Choose" emptyText="Nothing" searchPlaceholder="Find" />)
    const trigger = openSelect()
    expect(trigger.textContent).toBe('Choose')
    const input = await screen.findByPlaceholderText('Find')
    await waitFor(() => expect(document.activeElement).toBe(input))
    fireEvent.change(input, { target: { value: 'EXTR' } })
    expect(screen.getAllByRole('option').map(item => item.textContent)).toEqual(['Zero'])
    fireEvent.change(input, { target: { value: 'absent' } })
    expect(screen.getByText('Nothing')).toBeTruthy()
    fireEvent.keyDown(input, { key: 'Escape' })
    await waitFor(() => expect(trigger.getAttribute('aria-expanded')).toBe('false'))
    view.rerender(<Select options={rows} searchable={false} />)
    expect(screen.getByRole('combobox').dataset.slot).toBe('select-trigger')
  })

  it.each([false, true])('opens by pointer and closes when disabled (searchable=%s)', async searchable => {
    const props = { options, searchable, 'aria-label': 'Account', 'aria-describedby': 'hint' }
    const view = render(<Select {...props} />)
    const trigger = screen.getByRole('combobox', { name: 'Account' })
    expect(trigger.getAttribute('aria-describedby')).toBe('hint')
    fireEvent.pointerDown(trigger, { pointerType: 'mouse', button: 0 })
    fireEvent.mouseDown(trigger, { button: 0 })
    fireEvent.mouseUp(trigger, { button: 0 })
    fireEvent.click(trigger)
    await screen.findByRole('listbox')
    view.rerender(<Select {...props} disabled />)
    await waitFor(() => expect(trigger.getAttribute('aria-expanded')).toBe('false'))
    view.rerender(<Select {...props} />)
    expect(trigger.getAttribute('aria-expanded')).toBe('false')
  })

  it('selects by keyboard from a plain list and returns focus to its trigger', async () => {
    const change = vi.fn()
    render(<Select options={options} modelValue="1" onChange={change} />)
    const trigger = openSelect()
    const first = await screen.findByRole('option', { name: 'String' })
    await waitFor(() => expect(document.activeElement).toBe(first))
    fireEvent.keyDown(first, { key: 'ArrowDown' })
    const next = screen.getByRole('option', { name: 'Number' })
    await waitFor(() => expect(document.activeElement).toBe(next))
    fireEvent.keyDown(next, { key: 'Enter' })
    expect(change.mock.calls).toEqual([[1, options[1]]])
    await waitFor(() => expect(document.activeElement).toBe(trigger))
  })

  it('does not submit a form or select during IME composition or on an empty search', async () => {
    const change = vi.fn()
    render(<Select options={options} searchable searchPlaceholder="Find" onChange={change} />)
    const trigger = openSelect()
    const input = await screen.findByPlaceholderText('Find')
    fireEvent.input(input, { inputType: 'insertText', target: { value: 'Num' } })
    fireEvent.keyDown(input, { key: 'Enter', isComposing: true })
    expect(change).not.toHaveBeenCalled()
    fireEvent.input(input, { inputType: 'insertText', target: { value: 'absent' } })
    expect(fireEvent.keyDown(input, { key: 'Enter' })).toBe(false)
    expect(trigger.getAttribute('aria-expanded')).toBe('true')
    expect(change).not.toHaveBeenCalled()
  })

  it('creates a trimmed custom value on Enter and renders the raw model when it is not listed', async () => {
    const change = vi.fn()
    render(<Select options={[]} modelValue="existing" searchable creatable creatablePrefix="Add" valueKey="id" labelKey="name" searchPlaceholder="Search" onChange={change} />)
    expect(openSelect().textContent).toBe('existing')
    const input = await screen.findByPlaceholderText('Search')
    fireEvent.input(input, { inputType: 'insertText', target: { value: '  new  ' } })
    const item = await screen.findByRole('option', { name: 'Add "new"' })
    await waitFor(() => expect(item.hasAttribute('data-highlighted')).toBe(true))
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(change.mock.calls).toEqual([['new', { id: 'new', name: 'Add "new"', _creatable: true }]])
  })

  it('indicates a pending option list immediately without flashing a loading label on fast lookups', () => {
    vi.useFakeTimers()
    const view = render(<Select options={[]} loading disabled />)
    expect(screen.getByRole('combobox').getAttribute('aria-busy')).toBe('true')
    act(() => vi.advanceTimersByTime(LOADING_DELAY_MS - 1))
    expect(screen.queryByText(translate('common.loading'))).toBeNull()
    view.rerender(<Select options={options} modelValue="1" />)
    act(() => vi.advanceTimersByTime(LOADING_DELAY_MS))
    expect(screen.queryByText(translate('common.loading'))).toBeNull()
    expect(screen.getByRole('combobox').getAttribute('aria-busy')).toBeNull()
    expect(screen.getByText('String')).toBeTruthy()
  })

  it('debounces remote input only, keeps server results, and cancels pending searches on close and unmount', async () => {
    const search = vi.fn()
    const change = vi.fn()
    const props = { remote: true, searchable: false, onSearch: search, onChange: change, searchPlaceholder: 'Find' }
    const view = render(<Select {...props} options={[]} loading />)
    const trigger = openSelect()
    const input = await screen.findByPlaceholderText('Find')
    expect(await screen.findByText(translate('common.loading'))).toBeTruthy()
    expect(trigger.getAttribute('aria-busy')).toBe('true')
    vi.useFakeTimers()
    fireEvent.change(input, { target: { value: 'one' } })
    fireEvent.change(input, { target: { value: ' two ' } })
    act(() => vi.advanceTimersByTime(299))
    expect(search).not.toHaveBeenCalled()
    act(() => vi.advanceTimersByTime(1))
    expect(search.mock.calls).toEqual([['two']])
    view.rerender(<Select {...props} options={options} />)
    expect(screen.getAllByRole('option')).toHaveLength(options.length)
    fireEvent.change(input, { target: { value: 'pending' } })
    choose('Number')
    expect(change.mock.calls).toEqual([[1, options[1]]])
    act(() => vi.advanceTimersByTime(350))
    expect(search).toHaveBeenCalledTimes(1)
    openSelect()
    const reopened = screen.getByPlaceholderText('Find') as HTMLInputElement
    expect(reopened.value).toBe('')
    fireEvent.change(reopened, { target: { value: 'last' } })
    view.unmount()
    act(() => vi.advanceTimersByTime(350))
    expect(search).toHaveBeenCalledTimes(1)
  })
})
