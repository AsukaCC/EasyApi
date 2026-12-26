import { cleanup, render } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { generatePassword, passwordIssue } from '@/utils/passwordPolicy'
import PasswordStrength from '../PasswordStrength'

vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
afterEach(cleanup)

it('counts Unicode characters and UTF-8 bytes independently and ignores whitespace as a category', () => {
  expect(passwordIssue('字'.repeat(6) + '1')).toBe('auth.passwordTooShort')
  expect(passwordIssue('🪐'.repeat(6) + 'a')).toBe('auth.passwordTooShort')
  for (const value of ['字 '.repeat(6), 'a'.repeat(10), '3'.repeat(10), '!'.repeat(10)]) {
    expect(passwordIssue(value)).toBe('auth.passwordNeedsMix')
  }
  for (const value of ['字'.repeat(7) + '!', '3'.repeat(7) + '🪐', '字'.repeat(23) + '１', 'a'.repeat(71) + '1']) {
    expect(passwordIssue(value)).toBeNull()
  }
  expect(passwordIssue('字'.repeat(24) + '1')).toBe('auth.passwordTooLong')
  expect(passwordIssue('a'.repeat(72) + '!')).toBe('auth.passwordTooLong')
})

it('announces the requirement, the missing condition and the strength as the value changes', () => {
  const hint = (value: string) => <PasswordStrength id="rule" value={value} />
  const { getByRole, rerender } = render(hint(''))
  const status = getByRole('status')
  expect(status.textContent).toBe('auth.passwordHint')
  rerender(hint('a'.repeat(7)))
  expect(status.textContent).toContain('auth.passwordTooShort')
  rerender(hint('a'.repeat(8)))
  expect(status.textContent).toContain('auth.passwordWeak')
  expect(status.textContent).toContain('auth.passwordNeedsMix')
  rerender(hint('a'.repeat(7) + '1'))
  expect(status.textContent).toBe('auth.passwordMedium')
  rerender(hint(generatePassword()))
  expect(status.textContent).toBe('auth.passwordStrong')
  rerender(hint('字'.repeat(25)))
  expect(status.textContent).toContain('auth.passwordTooLong')
  rerender(hint(''))
  expect(status.textContent).toBe('auth.passwordHint')
})

it('generates compliant random passwords for administrators', () => {
  for (let n = 0; n < 40; n++) {
    const value = generatePassword()
    expect(value.length).toBe(16)
    expect(passwordIssue(value)).toBeNull()
  }
})
