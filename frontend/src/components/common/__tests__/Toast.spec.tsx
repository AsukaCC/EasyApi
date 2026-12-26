import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { LiquidProviders } from '@/components/liquid'
import { useAppStore } from '@/stores/app'
import { resetStores } from '@/ui/state'
import Toast from '../Toast'

vi.mock('@/api/admin/system', () => ({ checkUpdates: vi.fn(), getVersion: vi.fn() }))
vi.mock('@/api/auth', () => ({ getPublicSettings: vi.fn() }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))

afterEach(() => {
  cleanup()
  resetStores()
  vi.useRealTimers()
})

it('announces a stack, closes one message and auto-dismisses timed messages', () => {
  vi.useFakeTimers()
  const app = useAppStore()
  render(<LiquidProviders locale="en"><Toast /></LiquidProviders>)
  act(() => {
    app.showError('Invalid code', 5000)
    app.showWarning('Warning', 4000)
    app.showSuccess('Saved', 3000)
    app.showToast('info', 'Notice')
  })
  const stack = screen.getByText('Invalid code').closest('[aria-live="polite"]')
  expect(stack?.children.length).toBe(4)
  const close = screen.getAllByRole('button', { name: 'common.closeNotification' })
  fireEvent.click(close[1])
  expect(screen.queryByText('Warning')).toBeNull()
  act(() => vi.advanceTimersByTime(3000))
  expect(screen.queryByText('Saved')).toBeNull()
  expect(stack?.children.length).toBe(2)
  act(() => vi.advanceTimersByTime(2000))
  expect(screen.queryByText('Invalid code')).toBeNull()
  expect(screen.getByText('Notice')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'common.closeNotification' }))
  expect(stack?.children.length).toBe(0)
})
