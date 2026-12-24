import { describe, expect, it } from 'vitest'
import type { GatewayRules } from '@/api/admin/gateway'
import { initialRules, ruleError, rulePatch } from '../rules'

const sample: GatewayRules = {
  account_scheduling_thresholds: { openai: 90 },
  allow_user_view_error_requests: true, allow_ungrouped_key_scheduling: false,
  openai_fast_policy_settings: { rules: [] }, openai_ttft_mode: 'visible',
  openai_codex_client_version: '', openai_codex_client_version_synced: '1.0.0',
  openai_codex_version_auto_sync_enabled: true, min_codex_version: '', max_codex_version: '2.0.0',
  codex_cli_only_blacklist: ' [ { "originator": "test", "extension": 1 } ] ',
  codex_cli_only_whitelist: '', codex_cli_only_allow_app_server_clients: false,
  codex_cli_only_engine_fingerprint_signals: '[]',
}

describe('request rule changes', () => {
  const before = initialRules(sample)
  it('preserves imported client metadata when only admission changes', () => {
    const after = initialRules({ ...sample, account_scheduling_thresholds: { openai: 83 } })
    expect(rulePatch(before, after)).toEqual({
      changes: { account_scheduling_thresholds: { openai: 83 } },
      expected: { account_scheduling_thresholds: { openai: 90 } },
    })
  })

  it('never submits a synchronized version, sends both client bounds for comparison', () => {
    const after = initialRules({ ...sample, min_codex_version: '1.1.0', openai_codex_client_version_synced: '2.2.0' })
    expect(rulePatch(before, after)).toEqual({
      changes: { min_codex_version: '1.1.0', max_codex_version: '2.0.0' },
      expected: { min_codex_version: '', max_codex_version: '2.0.0' },
    })
  })

  it('blocks invalid client entries, thresholds and versions', () => {
    expect(ruleError(before, { ...before, allowed: [{ originator: 'example', agents: '', skip: false }] })).toBe('allowed')
    expect(ruleError(before, { ...before, signals: [{ type: 'header_exact', match: '/', required: true }] })).toBe('signals')
    for (const openai of [0, NaN, 101, 5.5]) {
      expect(ruleError(before, initialRules({ ...sample, account_scheduling_thresholds: { openai } }))).toBe('threshold')
    }
    expect(ruleError(before, initialRules({ ...sample, min_codex_version: '0.1' }))).toBe('version')
    expect(() => initialRules({ ...sample, codex_cli_only_whitelist: 'not-json' })).toThrow()
  })

  it('keeps explicit Fast/Flex rule order, model targets and applicable fallback actions', () => {
    const after = initialRules({ ...sample, openai_fast_policy_settings: { rules: [
      { service_tier: 'flex', scope: 'oauth', action: 'pass', user_ids: ['user-a'], model_whitelist: [' test-* ', ''], fallback_action: 'block', fallback_error_message: 'restricted' },
      { service_tier: 'priority', scope: 'apikey', action: 'filter', fallback_action: 'block', error_message: 'unused' },
    ] } })
    const wire = JSON.parse(JSON.stringify(rulePatch(before, after)))
    expect(wire.expected).toEqual({ openai_fast_policy_settings: { rules: [] } })
    expect(wire.changes.openai_fast_policy_settings.rules).toEqual([
      { service_tier: 'flex', scope: 'oauth', action: 'pass', user_ids: ['user-a'], model_whitelist: ['test-*'], fallback_action: 'block', fallback_error_message: 'restricted' },
      { service_tier: 'priority', scope: 'apikey', action: 'filter' },
    ])
  })
})
