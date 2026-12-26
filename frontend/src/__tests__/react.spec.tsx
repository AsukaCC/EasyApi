import { transferableAbortController } from 'node:util'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, waitFor } from '@testing-library/react'
import { RouterProvider } from 'react-router-dom'
import { createNavigation, RouterView } from '@/router/navigation'
import { LiquidProviders } from '@/components/liquid'
import Toggle from '@/components/common/Toggle'
import SearchInput from '@/components/common/SearchInput'
import LoginView from '@/views/auth/LoginView'

const auth = vi.hoisted(() => ({ login: vi.fn() }))
vi.mock('@/stores', () => ({
  useAppStore: () => ({
    fetchPublicSettings: async () => ({}),
    showError: vi.fn(),
    showSuccess: vi.fn(),
    showWarning: vi.fn(),
  }),
  useAuthStore: () => auth,
}))
vi.mock('@/components/layout', () => ({
  AuthLayout: ({ children }: { children: React.ReactNode }) => <main>{children}</main>,
}))

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.useRealTimers()
  window.history.replaceState(null, '', '/')
})

describe('React frontend', () => {
  it('defers protected page import until login and preserves the return URL', async () => {
    // React Router passes the controller's signal to Node's Request in jsdom.
    vi.stubGlobal('AbortController', transferableAbortController().constructor)
    vi.stubGlobal('scrollTo', vi.fn())
    const load = vi.fn(async () => ({ default: () => <main>Account</main> }))
    const router = createNavigation([
      { path: '/account', component: load },
      { path: '/login', component: async () => ({ default: LoginView }) },
    ])
    let authenticated = false
    auth.login.mockImplementation(async () => {
      authenticated = true
      return { requires_2fa: false }
    })
    router.beforeEach(async (to, _from, next) => {
      if (!authenticated && to.path === '/account') next({ path: '/login', query: { redirect: to.fullPath } })
      else next()
    })
    window.history.replaceState(null, '', '/account?tab=usage')
    const history = router.start(RouterView)
    try {
      const app = render(
        <LiquidProviders locale="en">
          <RouterProvider router={history} />
        </LiquidProviders>,
      )
      await waitFor(() => expect(app.container.querySelector('button[type="submit"]:enabled')).toBeTruthy())
      expect(load).not.toHaveBeenCalled()
      fireEvent.change(app.container.querySelector('#email')!, {
        target: { value: 'example@example.invalid' },
      })
      fireEvent.change(app.container.querySelector('#password')!, {
        target: { value: 'synthetic-example-only' },
      })
      fireEvent.submit(app.container.querySelector('form')!)
      await app.findByText('Account')
      expect(auth.login).toHaveBeenCalledOnce()
      expect(router.currentRoute.value.fullPath).toBe('/account?tab=usage')
    } finally {
      history.dispose()
    }
  })
  it('emits a single checked change from the Liquid switch', () => {
    const update = vi.fn()
    const app = render(
      <LiquidProviders locale="en">
        <Toggle modelValue={false} onUpdateModelValue={update} />
      </LiquidProviders>,
    )
    fireEvent.click(app.getByRole('switch'))
    expect(update).toHaveBeenCalledTimes(1)
    expect(update).toHaveBeenCalledWith(true)
  })
  it('cleans up delayed searches after a form is removed', () => {
    vi.useFakeTimers()
    const search = vi.fn(),
      update = vi.fn()
    const app = render(<SearchInput modelValue="" onUpdateModelValue={update} onSearch={search} />)
    fireEvent.change(app.getByRole('textbox'), { target: { value: 'abc' } })
    expect(update).toHaveBeenCalledWith('abc')
    app.unmount()
    vi.runAllTimers()
    expect(search).not.toHaveBeenCalled()
  })
})
