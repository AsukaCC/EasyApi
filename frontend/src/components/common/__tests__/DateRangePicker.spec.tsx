import { useState } from 'react'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { translate } from '@/i18n'
import DateRangePicker from '../DateRangePicker'

const name = (key: string) => translate('dates.' + key)
const dialog = () => screen.getByRole('dialog', { name: name('selectDateRange') })
const preset = (key: string) => within(dialog()).getByRole('button', { name: name(key) })
const dateFields = () => within(dialog()).getAllByRole('textbox') as HTMLInputElement[]
const changed = vi.fn()

async function click(element: HTMLElement) {
  await act(async () => { fireEvent.click(element) })
}

function Range({ start = '2026-09-12' }: { start?: string }) {
  const [startDate, setStart] = useState(start)
  const [endDate, setEnd] = useState('2026-09-13')
  return (
    <DateRangePicker startDate={startDate} endDate={endDate} onUpdateStartDate={setStart}
      onUpdateEndDate={setEnd} onChange={changed} />
  )
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date(2026, 8, 13, 12))
  changed.mockReset()
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

it('exposes the active preset, labelled date fields and one apply event', async () => {
  render(<Range />)
  const trigger = screen.getByRole('button', { name: name('last24Hours') })
  await click(trigger)
  expect(trigger.getAttribute('aria-controls')).toBe(dialog().id)
  expect(preset('last24Hours').getAttribute('aria-pressed')).toBe('true')
  expect(dialog().querySelectorAll('[aria-pressed]')).toHaveLength(8)
  expect(dateFields().map(field => field.labels?.[0]?.textContent)).toEqual([name('startDate'), name('endDate')])
  await click(preset('last7Days'))
  expect(trigger.textContent).toContain(name('last24Hours'))
  expect(dateFields().map(field => field.value)).toEqual(['2026-09-07', '2026-09-13'])
  expect(changed).not.toHaveBeenCalled()
  await click(preset('apply'))
  expect(changed).toHaveBeenCalledOnce()
  expect(changed).toHaveBeenCalledWith({ startDate: '2026-09-07', endDate: '2026-09-13', preset: '7days' })
  await waitFor(() => expect(trigger.textContent).toContain(name('last7Days')))
  expect(document.activeElement).toBe(trigger)
  await click(trigger)
  expect(preset('last7Days').getAttribute('aria-pressed')).toBe('true')
})

it.each(['outside', 'escape', 'toggle'])('discards unapplied edits on %s', async method => {
  render(<Range start="2026-09-13" />)
  const trigger = screen.getByRole('button')
  await click(trigger)
  fireEvent.click(preset('last30Days'))
  expect(trigger.textContent).toContain(name('today'))
  if (method === 'toggle') fireEvent.click(trigger)
  if (method === 'outside') fireEvent.click(document.body)
  if (method === 'escape') fireEvent.keyDown(document, { key: 'Escape' })
  expect(changed).not.toHaveBeenCalled()
  await waitFor(() => expect(trigger.textContent).toContain(name('today')))
  expect(trigger.getAttribute('aria-expanded')).toBe('false')
  await click(trigger)
  expect(dateFields().map(field => field.value)).toEqual(['2026-09-13', '2026-09-13'])
})

it('opens the current choice from the keyboard and restores focus on Escape', async () => {
  render(<Range />)
  const trigger = screen.getByRole('button')
  trigger.focus()
  fireEvent.keyDown(trigger, { key: 'ArrowDown' })
  await waitFor(() => expect(document.activeElement).toBe(preset('last24Hours')))
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
  expect(document.activeElement).toBe(trigger)
  expect(screen.queryByRole('dialog')).toBeNull()
})

it('rejects invalid edits and submits valid custom dates without a preset', async () => {
  render(<Range />)
  await click(screen.getByRole('button'))
  const [start, end] = dateFields()
  fireEvent.input(start, { target: { value: '2026-09-17' } })
  expect(preset('apply').hasAttribute('disabled')).toBe(true)
  fireEvent.input(start, { target: { value: '2026-09-02' } })
  fireEvent.change(start, { target: { value: '2026-09-02' } })
  fireEvent.input(end, { target: { value: '2026-09-10' } })
  fireEvent.change(end, { target: { value: '2026-09-10' } })
  await click(preset('apply'))
  expect(changed).toHaveBeenCalledWith({ startDate: '2026-09-02', endDate: '2026-09-10', preset: null })
})

it('dismisses the calendar before the range and restores the applied value on Escape in a field', async () => {
  render(<Range />)
  const trigger = screen.getByRole('button')
  await click(trigger)
  await click(preset('last7Days'))
  const calendar = within(dialog()).getAllByRole('button', { name: name('selectDate') })[0]
  await click(calendar)
  const days = screen.getByRole('dialog', { name: name('selectDate') })
  fireEvent.keyDown(days, { key: 'Escape' })
  expect(screen.queryByRole('dialog', { name: name('selectDate') })).toBeNull()
  expect(dialog()).toBeTruthy()
  const field = dateFields()[0]
  field.focus()
  fireEvent.keyDown(field, { key: 'Escape' })
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(document.activeElement).toBe(trigger)
  await click(trigger)
  expect(dateFields()[0].value).toBe('2026-09-12')
  expect(changed).not.toHaveBeenCalled()
})

it('recalculates relative presets and the allowed end date after midnight', async () => {
  vi.setSystemTime(new Date(2026, 8, 30, 23, 59))
  render(<Range />)
  const trigger = screen.getByRole('button')
  await click(trigger)
  await click(trigger)
  vi.setSystemTime(new Date(2026, 9, 1, 0, 1))
  await click(trigger)
  await click(preset('last7Days'))
  expect(dateFields().map(field => field.value)).toEqual(['2026-09-25', '2026-10-01'])
  fireEvent.input(dateFields()[1], { target: { value: '2026-10-02' } })
  expect(preset('apply').hasAttribute('disabled')).toBe(false)
  fireEvent.input(dateFields()[1], { target: { value: '2026-10-03' } })
  expect(preset('apply').hasAttribute('disabled')).toBe(true)
})
