import { describe, expect, it } from 'vitest'
import type { AdminGroup } from '@/types'
import type { GatewayPolicy } from '@/api/admin/gateway'
import { gatewayAliases, gatewayPaths } from '@/router/gateway'
import { initialModels, matchGroupModel, modelError, modelPatch } from '../models'
import { formatMinute, newShift, policyError, timeMinute } from '../policy'

function policy(): GatewayPolicy {
  return {
    strategy: 'smart', affinity: 'preferred', session_hours: 24,
    weights: [2.4, 1, 0, 1, 2, 3], reset_windows: [1, 1, 1], tolerance_minutes: 30,
    same_account_retries: 2, max_rotations: 3, max_retry_after_seconds: 60,
    key_concurrency: 0, key_rpm: 0, diagnostics: false, keep_off_shift_sessions: true,
    timezone: 'Asia/Shanghai', shifts: [],
  }
}

describe('OpenAI scheduling form', () => {
  it('separates disabled limits from invalid or missing numbers', () => {
    expect(policyError(policy())).toBeNull()
    for (const key_rpm of [-1, 1.5, 2 ** 32, NaN]) expect(policyError({ ...policy(), key_rpm })).toBe('limits')
    expect(policyError({ ...policy(), max_rotations: 32 })).toBe('limits')
    expect(policyError({ ...policy(), session_hours: 0 })).toBe('limits')
  })

  it('requires a complete scoring vector and at least one non-zero signal', () => {
    for (const weights of [[], Array(6).fill(0), [1, 1, 1, 1, 1, 1.01], [1, 1, 0, 0, 11, 0]]) {
      expect(policyError({ ...policy(), weights })).toBe('weights')
    }
    expect(policyError({ ...policy(), reset_windows: [1, 1] })).toBe('weights')
  })

  it('distinguishes midnight as an end time and supports overnight shifts', () => {
    expect(timeMinute('00:00')).toBe(0)
    expect(timeMinute('00:00', true)).toBe(1440)
    expect(formatMinute(1440)).toBe('00:00')
    expect(timeMinute('08:60')).toBeNaN()
    expect(formatMinute(NaN)).toBe('')
    const shift = { ...newShift(), start_minute: 1380, end_minute: 180, accounts: ['a'] }
    expect(policyError({ ...policy(), shifts: [shift] })).toBeNull()
    for (const invalid of [newShift(), { ...shift, days: [] }, { ...shift, start_minute: 180 }]) {
      expect(policyError({ ...policy(), shifts: [invalid] })).toBe('shifts')
    }
    expect(policyError({ ...policy(), timezone: ' ' })).toBe('timezone')
  })
})

describe('model management', () => {
  const initial = initialModels({
    model_forwarding: { 'gpt-*': 'fallback', 'gpt-test-*': 'prefix', 'gpt-test-small': 'one', one: 'two' },
    models_list_config: { enabled: true, models: ['previously-saved', 'current'] },
  } as AdminGroup, ['current', 'candidate'])

  it('previews exact, longest prefix and pass-through matches without a second rewrite', () => {
    const match = (model: string) => matchGroupModel(initial.mappings, model)
    expect(match(' gpt-test-small ')).toBe('one')
    expect(match('gpt-test-large')).toBe('prefix')
    expect(match('gpt-other')).toBe('fallback')
    expect(match('other')).toBe('other')
    expect(match(' ')).toBe('')
    expect(matchGroupModel([{ from: '*', to: 'default' }], 'other')).toBe('default')
  })

  it('only patches changed fields and preserves saved models missing from the latest candidates', () => {
    expect(modelPatch(initial, initial)).toStrictEqual({})
    expect(modelPatch(initial, { ...initial, mappings: [] })).toStrictEqual({ model_forwarding: {} })
    expect(modelPatch(initial, { ...initial, catalog: { ...initial.catalog, enabled: false } }))
      .toStrictEqual({ models_list_config: { enabled: false, models: ['previously-saved', 'current'] } })
    expect(initial.catalog.items.find(item => item.id === 'candidate')?.selected).toBe(false)
  })

  it('blocks ambiguous rules and empty custom lists', () => {
    expect(modelError(initial)).toBeNull()
    for (const from of ['a*b', 'gpt-* ', '', 'a b']) {
      expect(modelError({ ...initial, mappings: [...initial.mappings, { from, to: 'target' }] })).toBe('mapping')
    }
    expect(modelError({ ...initial, catalog: { ...initial.catalog, items: [] } })).toBe('empty')
  })
})

it('every old gateway address points directly to a canonical page', () => {
  const canonical = Object.values(gatewayPaths)
  expect(new Set(gatewayAliases.map(([old]) => old)).size).toBe(gatewayAliases.length)
  for (const [old, target] of gatewayAliases) {
    expect(canonical).not.toContain(old)
    expect(canonical).toContain(target)
  }
  expect(Object.fromEntries(gatewayAliases)['/admin/channels/pricing']).toBe(gatewayPaths.models)
})
