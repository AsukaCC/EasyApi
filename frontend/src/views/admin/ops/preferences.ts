import { opsAPI } from '@/api/admin/ops'
import type {
  OpsAdvancedSettings, OpsAlertFields, OpsMetricThresholds, OpsNotificationFields, OpsSettingsPatch,
} from '@/api/admin/ops'

export const sections = ['general', 'thresholds', 'alerts', 'email'] as const
export type PreferenceSection = typeof sections[number]
export type Alerts = OpsAlertFields
export type Mail = Omit<OpsNotificationFields, 'recipients'> & { recipients: string }
export type Preferences =
  | { section: 'general'; value: OpsAdvancedSettings }
  | { section: 'thresholds'; value: OpsMetricThresholds }
  | { section: 'alerts'; value: Alerts }
  | { section: 'email'; value: Mail }

export const metricFields = [
  'sla_percent_min', 'ttft_p99_ms_max', 'request_error_rate_percent_max', 'upstream_error_rate_percent_max',
] as const
export const retentionFields = [
  'error_log_retention_days', 'minute_metrics_retention_days', 'hourly_metrics_retention_days',
] as const
export const errorFields = [
  'ignore_context_canceled', 'ignore_no_available_accounts', 'ignore_insufficient_balance_errors', 'ignore_count_tokens_errors',
] as const
const generalFields = [
  'data_retention', 'auto_refresh_enabled', 'auto_refresh_interval_seconds', 'display_alert_events',
  'display_openai_token_stats', ...errorFields,
] as const

// A missing metric and a cleared input both mean an unset threshold.
// Keep the old value for each edited field so concurrent changes are detected.
export function edits<T extends object>(before: T, next: T, keys: readonly (keyof T)[]): OpsSettingsPatch<T> {
  const changed = keys.filter(key => JSON.stringify(before[key] ?? null) !== JSON.stringify(next[key] ?? null))
  const pick = (settings: T) => Object.fromEntries(changed.map(key => [key, settings[key] ?? null])) as Partial<T>
  return { expected: pick(before), changes: pick(next) }
}

export function recipients(raw: string) {
  return [...new Set(raw.split(/[\s,，;；]+/).map(item => item.trim()).filter(Boolean))]
}

export async function loadPreferences(section: PreferenceSection, signal: AbortSignal): Promise<Preferences> {
  switch (section) {
    case 'general': return { section, value: await opsAPI.getAdvancedSettings({ signal }) }
    case 'thresholds': return { section, value: await opsAPI.getMetricThresholds({ signal }) }
    case 'alerts': {
      const { evaluation_interval_seconds, silencing } = await opsAPI.getAlertRuntimeSettings({ signal })
      return { section, value: { evaluation_interval_seconds, silencing } }
    }
    case 'email': {
      const { alert } = await opsAPI.getEmailNotificationConfig({ signal })
      const { enabled, min_severity, rate_limit_per_hour } = alert
      return { section, value: { enabled, min_severity, rate_limit_per_hour, recipients: (alert.recipients ?? []).join('\n') } }
    }
  }
}

export function savePreferences(before: Preferences, next: Preferences) {
  if (before.section === 'general' && next.section === 'general') {
    return opsAPI.updateAdvancedSettings(edits(before.value, next.value, generalFields))
  }
  if (before.section === 'thresholds' && next.section === 'thresholds') {
    const patch = edits(before.value, next.value, metricFields)
    if (Object.keys(patch.changes).length) return opsAPI.updateMetricThresholds(patch)
    return
  }
  if (before.section === 'alerts' && next.section === 'alerts') {
    return opsAPI.updateAlertRuntimeSettings(edits(before.value, next.value, ['evaluation_interval_seconds', 'silencing']))
  }
  if (before.section === 'email' && next.section === 'email') {
    const raw = before.value.recipients
    const original = raw ? raw.split('\n') : []
    const addresses = raw === next.value.recipients ? original : recipients(next.value.recipients)
    const patch = edits<OpsNotificationFields>(
      { ...before.value, recipients: original }, { ...next.value, recipients: addresses },
      ['enabled', 'recipients', 'rate_limit_per_hour', 'min_severity'],
    )
    if (Object.keys(patch.changes).length) return opsAPI.updateEmailNotificationConfig(patch)
    return
  }
  throw new Error('Settings section changed')
}

export function reducesRetention(before: Preferences, next: Preferences) {
  if (before.section !== 'general' || next.section !== 'general') return false
  const old = before.value.data_retention
  const keep = next.value.data_retention
  return keep.cleanup_enabled && (!old.cleanup_enabled || retentionFields.some(key => keep[key] < old[key]))
}

function integer(value: number, min: number, max: number) {
  return Number.isSafeInteger(value) && value >= min && value <= max
}

export function preferenceIssue(settings: Preferences) {
  switch (settings.section) {
    case 'general': {
      const { auto_refresh_interval_seconds, data_retention } = settings.value
      if (!integer(auto_refresh_interval_seconds, 15, 300)) return 'invalidRefresh'
      if (retentionFields.some(key => !integer(data_retention[key], 0, 365))) return 'invalidRetention'
      if (data_retention.cleanup_enabled && !data_retention.cleanup_schedule.trim()) return 'invalidSchedule'
      break
    }
    case 'thresholds':
      for (const key of metricFields) {
        const value = settings.value[key]
        if (value == null) continue
        if (!Number.isFinite(value) || value < 0 || (key !== 'ttft_p99_ms_max' && value > 100)) return 'invalidThreshold'
      }
      break
    case 'alerts': {
      const { evaluation_interval_seconds, silencing } = settings.value
      if (!integer(evaluation_interval_seconds, 1, 86400)) return 'invalidInterval'
      if (!silencing.enabled) break
      const entries = silencing.entries ?? []
      if ((!silencing.global_until_rfc3339 && !entries.length) ||
          (silencing.global_until_rfc3339 && !Number.isFinite(Date.parse(silencing.global_until_rfc3339))) ||
          entries.some(entry => !Number.isFinite(Date.parse(entry.until_rfc3339)))) return 'invalidSilence'
      break
    }
    case 'email': {
      const { rate_limit_per_hour, recipients: raw } = settings.value
      if (!integer(rate_limit_per_hour, 0, Number.MAX_SAFE_INTEGER)) return 'invalidRate'
      if (recipients(raw).some(email => !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email))) return 'invalidRecipients'
      break
    }
  }
  return ''
}
