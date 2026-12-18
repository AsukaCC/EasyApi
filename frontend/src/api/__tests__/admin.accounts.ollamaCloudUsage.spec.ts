import { beforeEach, describe, expect, it, vi } from 'vitest'

const { get, post, put, del } = vi.hoisted(() => ({
  get: vi.fn(),
  post: vi.fn(),
  put: vi.fn(),
  del: vi.fn()
}))

vi.mock('@/api/client', () => ({
  apiClient: { get, post, put, delete: del }
}))

import * as accounts from '@/api/admin/accounts'
describe('admin Ollama Cloud usage API', () => {
  beforeEach(() => {
    get.mockReset()
    post.mockReset()
    put.mockReset()
    del.mockReset()
  })

  it('does not expose retired global usage settings', () => {
    expect(accounts).not.toHaveProperty('getOllamaCloudUsageSettings')
    expect(accounts).not.toHaveProperty('updateOllamaCloudUsageSettings')
    expect(get).not.toHaveBeenCalled()
    expect(put).not.toHaveBeenCalled()
  })

  it('does not expose retired account operations through either client', () => {
    for (const client of [accounts, accounts.accountsAPI]) {
      for (const name of ['deleteOllamaCloudUsageSession', 'getOllamaCloudUsage', 'refreshOllamaCloudUsage',
        'saveOllamaCloudUsageSession', 'setOllamaCloudUsageAutoRefresh', 'getGrokMediaEligibility',
        'updateGrokMediaEligibility', 'getAntigravityDefaultModelMapping', 'refreshGeminiTier', 'batchRefreshGeminiTier']) {
        expect(client).not.toHaveProperty(name)
      }
    }
  })
})
