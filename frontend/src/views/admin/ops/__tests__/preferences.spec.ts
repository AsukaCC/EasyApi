import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { OpsAdvancedSettings } from '@/api/admin/ops'
import { loadPreferences, preferenceIssue, recipients, reducesRetention, savePreferences, type Preferences } from '../preferences'

const api = vi.hoisted(() => ({
  getAlertRuntimeSettings: vi.fn(), getEmailNotificationConfig: vi.fn(),
  updateAlertRuntimeSettings: vi.fn(), updateEmailNotificationConfig: vi.fn(),
  updateAdvancedSettings: vi.fn(), updateMetricThresholds: vi.fn(),
}))
vi.mock('@/api/admin/ops', () => ({ opsAPI: api }))

function general(): OpsAdvancedSettings {
  return {
    openai_account_quota_auto_pause: { default_threshold_5h: 0.75, default_threshold_7d: 0.8 },
    auto_refresh_enabled: false, auto_refresh_interval_seconds: 30,
    aggregation: { aggregation_enabled: true }, ignore_context_canceled: true, ignore_count_tokens_errors: true,
    ignore_no_available_accounts: false, ignore_insufficient_balance_errors: true, ignore_invalid_api_key_errors: true,
    display_alert_events: true, display_openai_token_stats: false,
    data_retention: { cleanup_enabled: true, cleanup_schedule: '0 2 * * *', error_log_retention_days: 20,
      minute_metrics_retention_days: 10, hourly_metrics_retention_days: 60 },
  }
}

describe('monitoring preferences', () => {
  beforeEach(() => { vi.clearAllMocks() })

  it('does not submit scheduling, aggregation or unmodified settings with a refresh preference', async () => {
    await savePreferences({ section: 'general', value: general() }, {
      section: 'general', value: { ...general(), auto_refresh_enabled: true,
        openai_account_quota_auto_pause: { default_threshold_5h: 0, default_threshold_7d: 0 },
        aggregation: { aggregation_enabled: false } },
    })
    expect(api.updateAdvancedSettings).toHaveBeenCalledWith({
      expected: { auto_refresh_enabled: false }, changes: { auto_refresh_enabled: true },
    })
  })

  it('requires confirmation for enabling cleanup or shortening a retention period, including zero days', () => {
    const before: Preferences = { section: 'general', value: general() }
    const next: Preferences = { section: 'general', value: general() }
    next.value.data_retention.error_log_retention_days = 0
    expect(preferenceIssue(next)).toBe('')
    expect(reducesRetention(before, next)).toBe(true)
    next.value.data_retention.cleanup_enabled = false
    expect(reducesRetention(before, next)).toBe(false)
    expect(reducesRetention(next, before)).toBe(true)
    next.value.data_retention.error_log_retention_days = -1
    expect(preferenceIssue(next)).toBe('invalidRetention')
    next.value.auto_refresh_interval_seconds = 10
    expect(preferenceIssue(next)).toBe('invalidRefresh')
  })

  it('clears and restores one threshold without resetting others', async () => {
    const before: Preferences = { section: 'thresholds', value: { sla_percent_min: 99, ttft_p99_ms_max: 0 } }
    await savePreferences(before, { section: 'thresholds', value: { ...before.value, sla_percent_min: null } })
    expect(api.updateMetricThresholds).toHaveBeenCalledWith({
      expected: { sla_percent_min: 99 }, changes: { sla_percent_min: null },
    })
    await savePreferences({ section: 'thresholds', value: {} }, { section: 'thresholds', value: { sla_percent_min: 0 } })
    expect(api.updateMetricThresholds).toHaveBeenCalledWith({
      expected: { sla_percent_min: null }, changes: { sla_percent_min: 0 },
    })
    expect(preferenceIssue({ section: 'thresholds', value: { sla_percent_min: 110 } })).toBe('invalidThreshold')
  })

  it('keeps lock configuration and compatibility thresholds out of the alert editor', async () => {
    const silencing = { enabled: false, global_until_rfc3339: '', global_reason: '' }
    api.getAlertRuntimeSettings.mockResolvedValue({ silencing, evaluation_interval_seconds: 60,
      distributed_lock: { enabled: true }, thresholds: { sla_percent_min: 98 } })
    const before = await loadPreferences('alerts', new AbortController().signal)
    expect(before.value).toEqual({ silencing, evaluation_interval_seconds: 60 })
    await savePreferences(before, { section: 'alerts', value: { silencing, evaluation_interval_seconds: 77 } })
    expect(api.updateAlertRuntimeSettings).toHaveBeenCalledWith({
      expected: { evaluation_interval_seconds: 60 }, changes: { evaluation_interval_seconds: 77 },
    })
    expect(preferenceIssue({ section: 'alerts', value: { silencing: { ...silencing, enabled: true },
      evaluation_interval_seconds: 77 } })).toBe('invalidSilence')
  })

  it('keeps scheduled reports and delivery internals out of email edits and validates addresses', async () => {
    const alert = { enabled: true, min_severity: 'warning' as const, rate_limit_per_hour: 15 }
    api.getEmailNotificationConfig.mockResolvedValue({
      alert: { ...alert, recipients: [], include_resolved_alerts: true }, report: { enabled: true },
    })
    const before = await loadPreferences('email', new AbortController().signal)
    expect(before.value).toEqual({ ...alert, recipients: '' })
    const raw = 'one@example.test，two@example.test\none@example.test'
    expect(recipients(raw)).toEqual(['one@example.test', 'two@example.test'])
    expect(preferenceIssue({ section: 'email', value: { ...alert, recipients: 'invalid' } })).toBe('invalidRecipients')
    await savePreferences(before, { section: 'email', value: { ...alert, recipients: raw } })
    expect(api.updateEmailNotificationConfig).toHaveBeenCalledWith({
      expected: { recipients: [] }, changes: { recipients: ['one@example.test', 'two@example.test'] },
    })
  })
})
