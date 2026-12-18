import { describe, expect, it } from 'vitest'
import { buildCcSwitchImportDeeplink } from '../ccswitchImport'

describe('OpenAI CC Switch endpoint', () => {
  it.each([
    ['https://api.example.com', 'https://api.example.com/v1'],
    ['https://api.example.com/', 'https://api.example.com/v1'],
    ['https://api.example.com///', 'https://api.example.com/v1'],
    ['https://api.example.com/sub2api/', 'https://api.example.com/sub2api/v1']
  ])('normalizes %s for Codex', (baseUrl, endpoint) => {
    const url = new URL(buildCcSwitchImportDeeplink({
      baseUrl, platform: 'openai', providerName: 'Sub2API', apiKey: 'synthetic-key'
    }))
    expect(url.searchParams.get('endpoint')).toBe(endpoint)
    expect(url.searchParams.get('app')).toBe('codex')
    expect(url.searchParams.get('homepage')).toBe(baseUrl)
    expect(url.searchParams.get('model')).toBe('gpt-6.2-sol')
  })
})
