import type { EditableGatewayRules, GatewayRules, RulePatch } from '@/api/admin/gateway'
import type { OpenAIFastPolicyRule } from '@/api/admin/settings'

export type Topic = 'admission' | 'forwarding' | 'cooldown' | 'policies'
export type RuleDraft = EditableGatewayRules

export function initialRules(data: GatewayRules): RuleDraft {
  if (!Array.isArray(data.openai_fast_policy_settings?.rules)) throw new Error('Invalid service tier policy')
  return {
    allow_user_view_error_requests: data.allow_user_view_error_requests,
    allow_ungrouped_key_scheduling: data.allow_ungrouped_key_scheduling,
    account_scheduling_thresholds: data.account_scheduling_thresholds,
    openai_ttft_mode: data.openai_ttft_mode,
    openai_fast_policy_settings: data.openai_fast_policy_settings,
    openai_codex_client_version: data.openai_codex_client_version,
    openai_codex_version_auto_sync_enabled: data.openai_codex_version_auto_sync_enabled,
  }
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

export function ruleError(draft: RuleDraft) {
  const limit = draft.account_scheduling_thresholds.openai
  return !Number.isInteger(limit) || limit < 1 || limit > 100 ? 'threshold' : null
}

export function rulePatch(before: RuleDraft, draft: RuleDraft): RulePatch {
  const next = { ...draft }
  if (changed(before.openai_fast_policy_settings, next.openai_fast_policy_settings)) {
    next.openai_fast_policy_settings = { rules: next.openai_fast_policy_settings.rules.map(cleanRule) }
  }
  const keys = (Object.keys(before) as (keyof RuleDraft)[]).filter(key => changed(before[key], next[key]))
  const pick = (obj: RuleDraft) => Object.fromEntries(keys.map(key => [key, obj[key]]))
  return { expected: pick(before), changes: pick(next) }
}
