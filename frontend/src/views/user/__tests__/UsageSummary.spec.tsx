import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import UserUsageSummary from '@/components/user/UserUsageSummary'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }), getLocale: () => 'zh' }))

const stats = {
  total_requests: 14, total_tokens: 120, total_input_tokens: 40, total_output_tokens: 20,
  total_cache_creation_tokens: 10, total_cache_read_tokens: 50, total_cache_tokens: 60,
  total_actual_cost: 0.00125, total_cost: 0.0135, average_duration_ms: 1450,
}

afterEach(cleanup)

it('renders the totals in the page and preserves points, standard USD and cache detail', () => {
  const { container, rerender } = render(<UserUsageSummary stats={stats} />)
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(screen.getByText('14')).toBeTruthy()
  expect(screen.getByText('1.45 s')).toBeTruthy()
  expect(screen.getByText(/0.00125000/)).toBeTruthy()
  expect(container.querySelector('s')?.textContent).toBe('0.0135')
  const details = screen.getByRole('button', { name: 'usage.tokenDetails' })
  expect(details.getAttribute('aria-expanded')).toBe('false')
  fireEvent.click(details)
  expect(details.getAttribute('aria-expanded')).toBe('true')
  expect(screen.getByText('50.00%')).toBeTruthy()
  rerender(<UserUsageSummary stats={{
    ...stats, total_input_tokens: 0, total_cache_read_tokens: 0, total_cache_creation_tokens: 0,
    total_cache_tokens: 0, total_tokens: 20, total_requests: 6, average_duration_ms: 0,
  }} />)
  expect(screen.getByText('0.00%')).toBeTruthy()
  expect(screen.getByText('0 ms')).toBeTruthy()
  expect(screen.getByText('6')).toBeTruthy()
  expect(screen.queryByText('14')).toBeNull()
})
