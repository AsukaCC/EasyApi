import { cleanup, fireEvent, render, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, expect, it, vi } from 'vitest'
import { LiquidProviders } from '@/components/liquid'
import { createNavigation } from '@/router/navigation'
import RegisterView from '../RegisterView'

const state = vi.hoisted(() => ({
  verifyEmail: false,
  register: vi.fn(),
}))

vi.mock('@/stores', () => ({
  useAppStore: () => ({
    fetchPublicSettings: async () => ({ registration_enabled: true, email_verify_enabled: state.verifyEmail }),
    showError: vi.fn(),
    showSuccess: vi.fn(),
  }),
  useAuthStore: () => ({ register: state.register }),
}))
vi.mock('@/components/layout', async () => ({
  AuthLayout: (await import('@/components/layout/AuthLayout')).default,
}))

afterEach(() => {
  cleanup()
  sessionStorage.removeItem('register_data')
  vi.clearAllMocks()
})

it.each([false, true])('requires matching passwords before registration (verify email: %s)', async verifyEmail => {
  state.verifyEmail = verifyEmail
  createNavigation(['/login', '/register', '/dashboard', '/email-verify'].map(path => ({
    path, component: async () => ({ default: RegisterView }),
  })))
  const { container } = render(
    <MemoryRouter initialEntries={['/register']}>
      <LiquidProviders locale="en"><RegisterView /></LiquidProviders>
    </MemoryRouter>,
  )
  await waitFor(() => expect(container.querySelector('#password:enabled')).toBeTruthy())
  const field = (id: string) => container.querySelector<HTMLInputElement>('#' + id)!
  const change = (id: string, value: string) => fireEvent.change(field(id), { target: { value } })
  const submit = () => fireEvent.submit(container.querySelector('form')!)
  const password = crypto.randomUUID()
  change('email', 'register@example.test')
  const button = container.querySelector<HTMLButtonElement>('button[type="submit"]')!
  expect(button.disabled).toBe(true)
  const weak = 'x'.repeat(10)
  change('password', weak)
  change('confirmPassword', weak)
  expect(button.disabled).toBe(true)
  expect(field('password').getAttribute('aria-invalid')).toBe('true')
  submit()
  expect(state.register).not.toHaveBeenCalled()
  expect(sessionStorage.getItem('register_data')).toBeNull()

  change('confirmPassword', '')
  change('password', password)
  expect(field('password').getAttribute('aria-invalid')).toBe('false')
  expect(button.disabled).toBe(false)
  expect(field('confirmPassword').autocomplete).toBe('new-password')
  expect(field('confirmPassword').required).toBe(true)
  submit()
  expect(field('confirmPassword').getAttribute('aria-invalid')).toBe('true')
  change('confirmPassword', password + ' ')
  submit()
  expect(container.querySelector('#confirm-password-error')?.textContent).toBeTruthy()
  change('confirmPassword', password)
  expect(container.querySelector('#confirm-password-error')).toBeNull()
  change('password', password + 'x')
  submit()
  expect(field('confirmPassword').getAttribute('aria-invalid')).toBe('true')
  expect(state.register).not.toHaveBeenCalled()
  expect(sessionStorage.getItem('register_data')).toBeNull()

  change('password', password)
  submit()
  if (verifyEmail) {
    await waitFor(() => expect(Boolean(sessionStorage.getItem('register_data'))).toBe(true))
    expect(state.register).not.toHaveBeenCalled()
  } else {
    await waitFor(() => expect(state.register).toHaveBeenCalledTimes(1))
    expect(sessionStorage.getItem('register_data')).toBeNull()
  }
  const payload = verifyEmail ? JSON.parse(sessionStorage.getItem('register_data')!) : state.register.mock.calls[0][0]
  expect(payload.password === password).toBe(true)
  expect(Object.keys(payload).some(key => /confirm/i.test(key))).toBe(false)
})
