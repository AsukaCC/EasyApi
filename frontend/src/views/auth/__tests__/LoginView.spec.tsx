import { cleanup, fireEvent, render, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { LiquidProviders } from '@/components/liquid'
import { createNavigation } from '@/router/navigation'
import LoginView from '../LoginView'

const state = vi.hoisted(() => ({
  settings: {} as Record<string, unknown>,
  login: vi.fn(),
}))

vi.mock('@/stores', () => ({
  useAppStore: () => ({
    siteName: state.settings.site_name,
    siteLogo: state.settings.site_logo,
    fetchPublicSettings: async () => state.settings,
    showError: vi.fn(),
  }),
  useAuthStore: () => ({ login: state.login }),
}))
vi.mock('@/components/layout', async () => ({
  AuthLayout: (await import('@/components/layout/AuthLayout')).default,
}))

async function mountLogin(settings: Record<string, unknown> = {}) {
  state.settings = settings
  createNavigation(['/login', '/register', '/forgot-password'].map((path) => ({
    path, component: async () => ({ default: LoginView }),
  })))
  const app = render(
    <MemoryRouter initialEntries={['/login']}>
      <LiquidProviders locale="en">
        <LoginView />
      </LiquidProviders>
    </MemoryRouter>,
  )
  await waitFor(() => expect(app.container.querySelector('button[type="submit"]:enabled')).toBeTruthy())
  return app
}

afterEach(() => {
  cleanup()
  vi.clearAllMocks()
})

describe('Login form', () => {
  it('keeps the EasyApi mark unclipped and preserves custom branding', async () => {
    const standard = await mountLogin({ site_name: 'EasySub2api' })
    const mark = standard.container.querySelector('header img')!
    expect(mark.getAttribute('src')).toBe('/logo.svg')
    expect(mark.className).not.toContain('rounded')
    expect(standard.container.querySelector('h1')?.textContent).toBe('EasyApi')
    standard.unmount()

    const custom = await mountLogin({ site_name: 'Sample Site', site_logo: '/custom.png' })
    const uploaded = custom.container.querySelector('header img')!
    expect(uploaded.getAttribute('src')).toBe('/custom.png')
    expect(uploaded.classList.contains('rounded-xl')).toBe(true)
    expect(custom.container.querySelector('h1')?.textContent).toBe('Sample Site')
  })

  it('keeps sign-in fields mounted when changing the theme and separates preferences from authentication', async () => {
    const { container, getByTestId } = await mountLogin()
    const switcher = getByTestId('login-theme')
    const root = document.documentElement
    const wasDark = root.classList.contains('dark')
    const stored = localStorage.getItem('theme')
    const email = container.querySelector<HTMLInputElement>('#email')!
    const password = container.querySelector<HTMLInputElement>('#password')!
    for (const control of [switcher, getByTestId('login-locale')]) {
      expect(control.closest('header')).toBeTruthy()
      expect(control.getAttribute('aria-label')).toBeTruthy()
      expect(control.getAttribute('type')).toBe('button')
    }
    const background = container.querySelector('svg.login-visual')
    expect(background?.getAttribute('aria-hidden')).toBe('true')
    expect(background?.getAttribute('focusable')).toBe('false')
    expect(background?.querySelector('image, a, [tabindex]')).toBeNull()
    fireEvent.change(email, { target: { value: 'theme@example.invalid' } })
    try {
      fireEvent.click(switcher)
      expect(root.classList.contains('dark')).toBe(!wasDark)
      expect(localStorage.getItem('theme')).toBe(wasDark ? 'light' : 'dark')
      expect(container.querySelector('svg.login-visual')).toBe(background)
      expect(container.querySelector('#email')).toBe(email)
      expect(email.value).toBe('theme@example.invalid')
      expect(container.querySelector('#password')).toBe(password)
      expect(password.type).toBe('password')
      expect(state.login).not.toHaveBeenCalled()
    } finally {
      root.classList.toggle('dark', wasDark)
      if (stored === null) localStorage.removeItem('theme')
      else localStorage.setItem('theme', stored)
    }
  })

  it('keeps each icon and the single visibility control inside its input, without submitting', async () => {
    const { container } = await mountLogin({ site_name: 'EasySub2api' })
    expect(container.querySelector('h1')?.textContent).toBe('EasyApi')
    expect(container.querySelector('footer')?.textContent).toContain('EasyApi')
    const email = container.querySelector<HTMLInputElement>('#email')!
    const password = container.querySelector<HTMLInputElement>('#password')!
    for (const field of [email, password]) {
      expect(field.labels?.length).toBe(1)
      expect(field.closest('[data-slot="input"]')?.querySelector('[data-slot="input-start-addon"] svg')).toBeTruthy()
    }
    expect(email.autocomplete).toBe('email')
    expect(password.autocomplete).toBe('current-password')
    const buttons = container.querySelectorAll<HTMLButtonElement>('[data-slot="input-password-toggle"]')
    expect(buttons).toHaveLength(1)
    const toggle = buttons[0]
    expect(password.closest('[data-slot="input"]')?.contains(toggle)).toBe(true)
    expect(toggle.type).toBe('button')
    expect(toggle.getAttribute('aria-label')).toBeTruthy()
    expect(password.type).toBe('password')
    fireEvent.click(toggle)
    expect(password.type).toBe('text')
    expect(toggle.getAttribute('aria-pressed')).toBe('true')
    fireEvent.click(toggle)
    expect(password.type).toBe('password')
    expect(state.login).not.toHaveBeenCalled()
  })

  it.each([
    [false, true, true],
    [false, false, true],
    [false, true, false],
    [true, true, true],
  ])('respects backend mode %s, registration %s and recovery %s', async (backend, register, reset) => {
    const { container } = await mountLogin({
      site_name: 'Sample Site',
      backend_mode_enabled: backend,
      registration_enabled: register,
      password_reset_enabled: reset,
      google_oauth_enabled: true,
    })
    expect(container.querySelector('h1')?.textContent).toBe('Sample Site')
    expect(container.querySelector('footer')?.textContent).toContain('Sample Site')
    expect(Boolean(container.querySelector('a[href="/register"]'))).toBe(register && !backend)
    expect(Boolean(container.querySelector('a[href="/forgot-password"]'))).toBe(reset && !backend)
    const methods = container.querySelectorAll('main .login-card button[title]:not([data-slot="input-password-toggle"])')
    expect(methods).toHaveLength(backend ? 0 : 1)
    expect(container.querySelectorAll('form button[type="submit"]')).toHaveLength(1)
  })
})
