import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { LiquidProviders } from '@/components/liquid'
import type { User, UserAuthBindingStatus } from '@/types'
import ProfileIdentityBindingsSection from '../ProfileIdentityBindingsSection'
import ProfileTotpCard from '../ProfileTotpCard'

const api = vi.hoisted(() => ({
  getStatus: vi.fn(), unbindAuthIdentity: vi.fn(), startOAuthBinding: vi.fn(),
  showError: vi.fn(), showSuccess: vi.fn(), signIn: vi.fn(),
}))
vi.mock('@/api', () => ({ totpAPI: api }))
vi.mock('@/api/user', () => api)
vi.mock('@/stores/app', () => ({ useAppStore: () => api }))
vi.mock('../useProfileSignIn', () => ({ useProfileSignIn: () => api.signIn }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))

const mount = (body: React.ReactElement) => render(<LiquidProviders locale="en">{body}</LiquidProviders>)
function bindings(google?: UserAuthBindingStatus) {
  const user = { email: 'member@example.test', auth_bindings: { google } } as User
  mount(<ProfileIdentityBindingsSection user={user} />)
}

beforeEach(() => { vi.resetAllMocks() })
afterEach(cleanup)

it('shows email without a third-party binding entry when Google is unconfigured', () => {
  bindings()
  expect(screen.getByText('member@example.test')).toBeTruthy()
  expect(screen.queryByText('Google')).toBeNull()
  expect(screen.queryByText('profile.authBindings.unbindAction')).toBeNull()
})

it('keeps the bind action usable when authorization cannot start', async () => {
  api.startOAuthBinding.mockRejectedValueOnce(new Error('Unavailable'))
  bindings({ bound: false, can_bind: true })
  const bind = screen.getByRole('button', { name: 'profile.authBindings.bindAction' }) as HTMLButtonElement
  fireEvent.click(bind)
  await waitFor(() => expect(api.showError).toHaveBeenCalledOnce())
  expect(bind.disabled).toBe(false)
  expect(api.signIn).not.toHaveBeenCalled()
})

it('does not offer removal of the only login method', () => {
  bindings({ bound: true, can_unbind: false })
  expect(screen.getByText('profile.authBindings.lastMethod')).toBeTruthy()
  expect(screen.queryByText('profile.authBindings.unbindAction')).toBeNull()
})

it('only unlinks Google after confirmation and clears the revoked session', async () => {
  bindings({ bound: true, can_unbind: true })
  const name = 'profile.authBindings.unbindAction'
  fireEvent.click(screen.getByRole('button', { name }))
  const dialog = await screen.findByRole('dialog')
  expect(api.unbindAuthIdentity).not.toHaveBeenCalled()
  fireEvent.click(within(dialog).getByRole('button', { name }))
  await waitFor(() => expect(api.signIn).toHaveBeenCalledOnce())
  expect(api.unbindAuthIdentity).toHaveBeenCalledWith('google')
})

it('offers enrollment by default even if a cached response has a disabled global flag', async () => {
  api.getStatus.mockResolvedValue({ feature_enabled: false, enabled: false })
  mount(<ProfileTotpCard />)
  expect(await screen.findByRole('button', { name: 'profile.totp.enable' })).toBeTruthy()
  expect(screen.queryByText('profile.totp.disable')).toBeNull()
})

it('retries an unavailable factor status instead of assuming enrollment is off', async () => {
  api.getStatus.mockRejectedValueOnce(new Error('Unavailable')).mockResolvedValueOnce({ enabled: true })
  mount(<ProfileTotpCard />)
  fireEvent.click(await screen.findByRole('button', { name: 'common.retry' }))
  expect(await screen.findByRole('button', { name: 'profile.totp.disable' })).toBeTruthy()
  expect(api.getStatus).toHaveBeenCalledTimes(2)
})
