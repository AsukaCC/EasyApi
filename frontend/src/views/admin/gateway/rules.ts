import type { GatewayRules, RulePatch } from '@/api/admin/gateway'
import type { OpenAIFastPolicyRule } from '@/api/admin/settings'
import { parseFingerprintSignalsToRows, serializeFingerprintRowsToJSON, type FingerprintSignalRow } from '../codexFingerprintSignals'

export type Topic = 'admission' | 'forwarding' | 'cooldown' | 'policies'

export interface ClientEntry {
  originator: string
  agents: string
  skip: boolean
}

export interface RuleDraft {
  values: GatewayRules
  denied: ClientEntry[]
  allowed: ClientEntry[]
  signals: FingerprintSignalRow[]
}

function clients(raw: string): ClientEntry[] {
  const rows = JSON.parse(raw.trim() || '[]')
  if (!Array.isArray(rows)) throw new Error('Invalid client list')
  return rows.map(row => ({
    originator: row?.originator || '',
    agents: (row?.ua_contains ?? []).join(', '),
    skip: row?.skip_engine_fingerprint === true,
  }))
}

export function initialRules(values: GatewayRules): RuleDraft {
  const signals = values.codex_cli_only_engine_fingerprint_signals
  if (!Array.isArray(JSON.parse(signals.trim() || '[]')) || !Array.isArray(values.openai_fast_policy_settings.rules)) {
    throw new Error('Invalid client policy')
  }
  return {
    values,
    denied: clients(values.codex_cli_only_blacklist),
    allowed: clients(values.codex_cli_only_whitelist),
    signals: parseFingerprintSignalsToRows(signals),
  }
}

function encode(entries: ClientEntry[]) {
  return entries.length ? JSON.stringify(entries.map(entry => ({
    originator: entry.originator.trim(),
    ua_contains: entry.agents.split(',').map(s => s.trim()).filter(Boolean),
    skip_engine_fingerprint: entry.skip || undefined,
  }))) : ''
}

function cleanRule(rule: OpenAIFastPolicyRule): OpenAIFastPolicyRule {
  const models = (rule.model_whitelist ?? []).map(v => v.trim()).filter(Boolean)
  return {
    service_tier: rule.service_tier,
    action: rule.action,
    scope: rule.scope,
    user_ids: rule.user_ids?.length ? rule.user_ids : undefined,
    error_message: rule.action === 'block' ? rule.error_message : undefined,
    model_whitelist: models.length ? models : undefined,
    fallback_action: models.length ? rule.fallback_action || 'pass' : undefined,
    fallback_error_message: models.length && rule.fallback_action === 'block' ? rule.fallback_error_message : undefined,
  }
}

const changed = (a: unknown, b: unknown) => JSON.stringify(a) !== JSON.stringify(b)

export function ruleError(before: RuleDraft, draft: RuleDraft) {
  const limit = draft.values.account_scheduling_thresholds.openai
  if (!Number.isInteger(limit) || limit < 1 || limit > 100) return 'threshold'
  if (changed(before.allowed, draft.allowed) && draft.allowed.some(row => !row.originator.trim() ||
    !row.agents.split(',').some(value => value.trim()))) return 'allowed'
  if (changed(before.denied, draft.denied) && draft.denied.some(row => !row.originator.trim() &&
    !row.agents.split(',').some(value => value.trim()))) return 'denied'
  if (changed(before.signals, draft.signals) && draft.signals.some(row =>
    !row.match.split('/').some(bit => bit.trim()))) return 'signals'
  for (const key of ['min_codex_version', 'max_codex_version'] as const) {
    const value = draft.values[key].trim()
    if (value && !/^\d+\.\d+\.\d+$/.test(value)) return 'version'
  }
  return null
}

// Keep unedited serialized fields byte-for-byte, including imported client lists.
export function rulePatch(before: RuleDraft, draft: RuleDraft): RulePatch {
  const old = before.values
  const next = { ...draft.values }
  if (changed(before.allowed, draft.allowed)) next.codex_cli_only_whitelist = encode(draft.allowed)
  if (changed(before.denied, draft.denied)) next.codex_cli_only_blacklist = encode(draft.denied)
  if (changed(before.signals, draft.signals)) {
    next.codex_cli_only_engine_fingerprint_signals = serializeFingerprintRowsToJSON(draft.signals)
  }
  if (changed(old.openai_fast_policy_settings, next.openai_fast_policy_settings)) {
    next.openai_fast_policy_settings = { rules: next.openai_fast_policy_settings.rules.map(cleanRule) }
  }
  const keys = new Set((Object.keys(next) as (keyof GatewayRules)[]).filter(key =>
    key !== 'openai_codex_client_version_synced' && changed(old[key], next[key])))
  if (keys.has('min_codex_version') || keys.has('max_codex_version')) {
    keys.add('min_codex_version')
    keys.add('max_codex_version')
  }
  const pick = (obj: GatewayRules) => Object.fromEntries([...keys].map(key => [key, obj[key]]))
  return { expected: pick(old), changes: pick(next) }
}
