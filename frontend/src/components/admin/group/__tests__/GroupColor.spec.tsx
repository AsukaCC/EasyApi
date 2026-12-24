import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { GroupColorField, GroupColorPicker, GroupSwatch, groupColor } from '../GroupColor'
import type { Group } from '@/types'

vi.mock('@/i18n', () => ({
  useI18n: () => ({
    t: (key: string, options?: { name: string }) => options?.name ?? key,
  }),
}))

afterEach(cleanup)

async function picker(onSave = vi.fn(async (_value: string) => true)) {
  const view = render(<GroupColorPicker name="Sample" value="#3B82F6" saving={false} onSave={onSave} />)
  const trigger = screen.getByRole('button', { name: 'Sample' })
  expect(trigger.textContent).toBe('')
  expect(view.container.textContent).not.toContain('#3B82F6')
  fireEvent.click(trigger)
  const popover = within(await screen.findByRole('dialog'))
  return { onSave, trigger, popover }
}

describe('group colors', () => {
  it('applies a preset immediately and closes after success', async () => {
    const { popover, onSave } = await picker()
    expect(popover.getByRole('button', { name: '#3B82F6' }).getAttribute('aria-pressed')).toBe('true')
    fireEvent.click(popover.getByRole('button', { name: '#14B8A6' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(onSave).toHaveBeenCalledTimes(1)
    expect(onSave).toHaveBeenCalledWith('#14B8A6')
  })

  it('does not write an unchanged preset or keep a discarded draft', async () => {
    const { popover, trigger, onSave } = await picker()
    fireEvent.change(popover.getByRole('textbox'), { target: { value: '#BAD' } })
    expect(popover.getByRole('button', { name: 'common.save' }).hasAttribute('disabled')).toBe(true)
    fireEvent.click(popover.getByRole('button', { name: '#3B82F6' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(onSave).not.toHaveBeenCalled()
    fireEvent.click(trigger)
    expect((await screen.findByRole<HTMLInputElement>('textbox')).value).toBe('#3B82F6')
  })

  it('normalizes a custom color, keeps a failed draft and lets the user retry', async () => {
    const onSave = vi.fn(async (_value: string) => true).mockResolvedValueOnce(false)
    const { popover } = await picker(onSave)
    const input = popover.getByRole<HTMLInputElement>('textbox')
    const submit = popover.getByRole('button', { name: 'common.save' })
    fireEvent.change(input, { target: { value: '#12ab34' } })
    expect(input.value).toBe('#12AB34')
    expect(onSave).not.toHaveBeenCalled()
    fireEvent.click(submit)
    await waitFor(() => expect(onSave).toHaveBeenCalledWith('#12AB34'))
    expect(input.value).toBe('#12AB34')
    expect(screen.getByRole('dialog')).toBeTruthy()
    fireEvent.click(submit)
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(onSave).toHaveBeenCalledTimes(2)
  })

  it('passes native color changes to the form without submitting', () => {
    const onChange = vi.fn()
    render(<GroupColorField value="#000000" label="Color" onChange={onChange} />)
    fireEvent.change(screen.getByLabelText('Color'), { target: { value: '#aabbcc' } })
    expect(onChange).toHaveBeenCalledWith('#AABBCC')
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('retains the read-only account swatch and the legacy group fallback', () => {
    const group = { id: 'sample-group', name: 'Sample', color: 'invalid' } as Group
    expect(groupColor(group)).toMatch(/^#[0-9A-F]{6}$/)
    expect(groupColor(group)).toBe(groupColor({ ...group, color: undefined }))
    render(<GroupSwatch group={group} />)
    expect(screen.getByRole('img', { name: 'Sample' })).toBeTruthy()
    expect(screen.queryByRole('button')).toBeNull()
  })
})
