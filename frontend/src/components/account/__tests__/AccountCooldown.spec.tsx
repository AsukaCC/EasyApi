import { cleanup, render } from '@testing-library/react'
import { afterEach, beforeAll, describe, expect, it } from 'vitest'
import { ensureRouteMessages, i18n } from '@/i18n'
import type { Account } from '@/types'
import AccountStatusIndicator from '../AccountStatusIndicator'

beforeAll(async () => {
  i18n.global.locale.value = 'en'
  await ensureRouteMessages('/admin/accounts/monitor', 'en')
})
afterEach(cleanup)

describe('account attribution cooldown', () => {
  const display = (state: Account['fingerprint_cooldown']) => (
    <AccountStatusIndicator compact account={{
      status: 'active', schedulable: !state, fingerprint_cooldown: state,
    } as Account} />
  )

  it('keeps the account on hold until the retest, then returns to its regular status', () => {
    const until = '2000-01-01T12:30:00Z'
    const { getByText, container, rerender } = render(display({ reason: 'mismatch', until, retesting: false }))
    expect(getByText(/Model mismatch/)).toBeTruthy()
    expect(getByText('Awaiting retest')).toBeTruthy()
    rerender(display({ reason: 'mismatch', until, retesting: true }))
    expect(getByText('Retesting')).toBeTruthy()
    rerender(display(undefined))
    expect(container.textContent).not.toContain('Cooldown')
    expect(container.querySelector('.account-list__status--success')).toBeTruthy()
  })

  it('shows a test timeout with the next check time', () => {
    const until = new Date(Date.now() + 86400000).toISOString()
    const { container, getByText } = render(display({ reason: 'timeout', until, retesting: false }))
    expect(getByText(/Test timed out/)).toBeTruthy()
    expect(container.querySelector('time')?.dateTime).toBe(until)
    expect(container.querySelector('time')?.textContent).toMatch(/^Retest /)
  })
})
