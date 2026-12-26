import { beforeEach, describe, expect, it, vi } from 'vitest'
import { apiClient } from '../client'
import { startOAuthBinding, unbindAuthIdentity, updateProfile } from '../user'
import { exchangePendingOAuthCompletion } from '../auth'

vi.mock('../client', () => ({
  apiClient: { post: vi.fn(), put: vi.fn(), delete: vi.fn() },
}))

describe('profile sign-in methods', () => {
  beforeEach(() => vi.clearAllMocks())

  it('starts a Google link via an authenticated POST with a fixed local return path', async () => {
    const redirect = { authorize_url: 'https://accounts.google.com/o/oauth2/v2/auth' }
    vi.mocked(apiClient.post).mockResolvedValue({ data: redirect })
    expect(await startOAuthBinding()).toEqual(redirect)
    expect(apiClient.post).toHaveBeenCalledWith('/user/auth-identities/bind/start', {
      provider: 'google', redirect_to: '/profile',
    })
  })

  it('unlinks only the selected Google account', async () => {
    vi.mocked(apiClient.delete).mockResolvedValue({ data: { google_bound: false } })
    await unbindAuthIdentity('google')
    expect(apiClient.delete).toHaveBeenCalledWith('/user/account-bindings/google')
  })

  it('exchanges a pending login without requesting any profile image', async () => {
    vi.mocked(apiClient.post).mockResolvedValue({ data: { provider: 'google' } })
    await exchangePendingOAuthCompletion()
    expect(apiClient.post).toHaveBeenCalledWith('/auth/oauth/pending/exchange', {})
  })

  it('saves the username independently of sign-in credentials', async () => {
    vi.mocked(apiClient.put).mockResolvedValue({ data: { username: 'Fixture' } })
    await updateProfile({ username: 'Fixture' })
    expect(apiClient.put).toHaveBeenCalledWith('/user', { username: 'Fixture' })
  })
})
