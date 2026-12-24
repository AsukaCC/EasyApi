import { apiClient } from '../client'
import { clearAdminSettingsMemoryCache, type OpenAIFastPolicySettings, type OpenAITTFTMode } from './settings'

export interface Shift {
  accounts: string[]
  groups: string[]
  days: number[]
  start_minute: number
  end_minute: number
}

export interface GatewayPolicy {
  strategy: 'smart' | 'round_robin' | 'sticky' | 'quota_reset_priority'
  affinity: 'strict' | 'preferred' | 'relaxed'
  session_hours: number
  weights: number[]
  reset_windows: number[]
  tolerance_minutes: number
  same_account_retries: number
  max_rotations: number
  max_retry_after_seconds: number
  key_concurrency: number
  key_rpm: number
  diagnostics: boolean
  keep_off_shift_sessions: boolean
  timezone: string
  shifts: Shift[]
}

export interface PolicyDocument {
  revision: number
  source: 'deployment' | 'admin'
  policy: GatewayPolicy
  fixed_session_seconds: number | null
  response_seconds: number
}

export interface ShiftTargets {
  accounts: { id: string; name: string }[]
  groups: { id: string; name: string }[]
  allow_groups: boolean
}

const endpoint = '/admin/gateway/policy'

export async function loadPolicy(signal: AbortSignal) {
  return (await apiClient.get<PolicyDocument>(endpoint, { signal })).data
}

export async function savePolicy(revision: number, policy: GatewayPolicy | null) {
  const { data } = await apiClient.put<PolicyDocument>(endpoint, { revision, policy })
  clearAdminSettingsMemoryCache()
  return data
}

export async function loadShiftTargets(signal: AbortSignal) {
  return (await apiClient.get<ShiftTargets>('/admin/gateway/targets', { signal })).data
}

export interface GatewayRules {
  allow_user_view_error_requests: boolean
  allow_ungrouped_key_scheduling: boolean
  account_scheduling_thresholds: { openai: number }
  openai_ttft_mode: OpenAITTFTMode
  openai_fast_policy_settings: OpenAIFastPolicySettings
  openai_codex_client_version: string
  openai_codex_client_version_synced: string
  openai_codex_version_auto_sync_enabled: boolean
  min_codex_version: string
  max_codex_version: string
  codex_cli_only_blacklist: string
  codex_cli_only_whitelist: string
  codex_cli_only_allow_app_server_clients: boolean
  codex_cli_only_engine_fingerprint_signals: string
}

export interface RulePatch {
  changes: Partial<GatewayRules>
  expected: Partial<GatewayRules>
}

export async function loadRules(signal: AbortSignal) {
  return (await apiClient.get<GatewayRules>('/admin/gateway/rules', { signal })).data
}

export async function saveRules(patch: RulePatch) {
  const { data } = await apiClient.put<GatewayRules>('/admin/gateway/rules', patch)
  clearAdminSettingsMemoryCache()
  return data
}
