import { act, cleanup, render, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { _resetNavigationLoadingInstance, useNavigationLoadingState } from '@/composables/useNavigationLoading'
import { LOADING_DELAY_MS } from '@/composables/useLoadingFeedback'
import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '../LoadingButtonContent'
import DataTable from '../DataTable'
import LoadingState from '../LoadingState'
import LoadingSpinner from '../LoadingSpinner'
import AccountTodayStatsCell from '@/components/account/AccountTodayStatsCell'

vi.mock('@/i18n', () => ({
  useI18n: () => ({ t: (key: string) => key }),
  getLocale: () => 'en',
}))

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  _resetNavigationLoadingInstance()
})

it.each(['page', 'section', 'inline'] as const)('announces one %s status and releases the progress indicator', variant => {
  vi.useFakeTimers()
  const progress = useNavigationLoadingState()
  const view = render(<LoadingState variant={variant} label="Fetching usage" />)
  act(() => vi.advanceTimersByTime(LOADING_DELAY_MS - 1))
  expect(view.queryByRole('status')).toBeNull()
  expect(progress.isLoading.value).toBe(false)
  act(() => vi.advanceTimersByTime(1))
  const status = view.getByRole('status')
  expect(status.textContent).toBe('Fetching usage')
  expect(status.querySelector('.loading-spinner')?.getAttribute('aria-hidden')).toBe('true')
  expect(progress.isLoading.value).toBe(variant !== 'inline')
  view.unmount()
  expect(progress.isLoading.value).toBe(false)
})

it('names a standalone spinner but hides decorative spinners from assistive technology', () => {
  vi.useFakeTimers()
  const { getByRole, queryByRole } = render(<><LoadingSpinner /><LoadingSpinner decorative /></>)
  expect(queryByRole('status')).toBeNull()
  act(() => vi.advanceTimersByTime(LOADING_DELAY_MS))
  expect(getByRole('status').getAttribute('aria-label')).toBe('common.loading')
})

it.each([true, false])('keeps the records mounted during a refresh (desktop %s)', async desktop => {
  vi.stubGlobal('matchMedia', () => ({
    matches: desktop, addEventListener: vi.fn(), removeEventListener: vi.fn(),
  }))
  const columns = [{ key: 'name', label: 'Account' }]
  const data = [{ id: 'a', name: 'Example' }]
  const list = (loading: boolean, rows = data) => (
    <DataTable loading={loading} columns={columns} data={rows} rowKey="id"
      slots={{ empty: () => <p>No records</p> }} />
  )
  const view = render(list(true, []))
  const table = view.container.querySelector<HTMLElement>('.data-table')!
  const content = table.querySelector(desktop ? '.data-table__viewport' : '.data-table__mobile-list')!
  expect(table.getAttribute('aria-busy')).toBe('true')
  expect(content.hasAttribute('inert')).toBe(true)
  expect(view.queryByText('No records')).toBeNull()
  expect(table.querySelector('.loading-spinner')).toBeNull()
  await within(table).findByRole('status')
  expect(table.querySelectorAll('.loading-spinner')).toHaveLength(1)
  expect(table.querySelectorAll('tbody tr, .data-table__mobile-card')).toHaveLength(0)

  view.rerender(list(false))
  const record = await view.findByText('Example')
  expect(content.hasAttribute('inert')).toBe(false)
  view.rerender(list(true))
  await waitFor(() => expect(content.hasAttribute('inert')).toBe(true))
  expect(view.getByText('Example')).toBe(record)
  expect((await within(table).findByRole('status')).textContent).toBe('common.loading')
  expect(table.querySelectorAll('.loading-spinner')).toHaveLength(1)

  view.rerender(list(false, []))
  await view.findByText('No records')
  expect(table.hasAttribute('aria-busy')).toBe(false)
  expect(content.hasAttribute('inert')).toBe(false)
  expect(table.querySelector('.loading-spinner')).toBeNull()

  const empty = view.getByText('No records')
  view.rerender(list(true, []))
  await waitFor(() => expect(table.getAttribute('aria-busy')).toBe('true'))
  expect(view.getByText('No records')).toBe(empty)
  expect(table.querySelector('.loading-spinner')).toBeNull()
  view.rerender(list(false, []))
  await waitFor(() => expect(table.hasAttribute('aria-busy')).toBe(false))
  expect(view.getByText('No records')).toBe(empty)
})

it('only uses a cell spinner while no statistics have been received', async () => {
  const view = render(<AccountTodayStatsCell loading />)
  expect((await view.findByRole('status')).classList.contains('loading-spinner')).toBe(true)
  view.rerender(<AccountTodayStatsCell loading stats={{ requests: 5, tokens: 777, cost: 1 }} />)
  await view.findByText('777')
  expect(view.queryByRole('status')).toBeNull()
})

it('cancels feedback when a fast load unmounts and restarts the delay for the next load', () => {
  vi.useFakeTimers()
  const progress = useNavigationLoadingState()
  const view = render(<LoadingState />)
  act(() => vi.advanceTimersByTime(LOADING_DELAY_MS - 5))
  view.rerender(null)
  view.rerender(<LoadingState />)
  act(() => vi.advanceTimersByTime(10))
  expect(view.queryByRole('status')).toBeNull()
  expect(progress.isLoading.value).toBe(false)
  view.unmount()
  expect(vi.getTimerCount()).toBe(0)
})

it('blocks duplicate actions immediately while keeping the original button text on fast requests', () => {
  vi.useFakeTimers()
  const buttons = (pending: boolean) => (
    <>
      <LiquidButton loading={pending} loadingText="Working">Save</LiquidButton>
      <LoadingButtonContent loading={pending} loadingText="Sending">Send</LoadingButtonContent>
    </>
  )
  const view = render(buttons(true))
  const button = view.getByRole('button') as HTMLButtonElement
  expect(button.disabled || button.hasAttribute('data-disabled')).toBe(true)
  expect(button.getAttribute('aria-busy')).toBe('true')
  expect(button.textContent).toBe('Save')
  expect(view.getByText('Send').getAttribute('aria-hidden')).toBeNull()
  expect(view.container.querySelector('.loading-spinner')).toBeNull()
  act(() => vi.advanceTimersByTime(LOADING_DELAY_MS - 1))
  view.rerender(buttons(false))
  act(() => vi.advanceTimersByTime(LOADING_DELAY_MS))
  expect(button.textContent).toBe('Save')
  expect(button.hasAttribute('aria-busy')).toBe(false)
  view.rerender(buttons(true))
  act(() => vi.advanceTimersByTime(LOADING_DELAY_MS))
  expect(button.textContent).toContain('Working')
  expect(view.getByText('Send').getAttribute('aria-hidden')).toBe('true')
  view.rerender(buttons(false))
  expect(button.textContent).toBe('Save')
})
