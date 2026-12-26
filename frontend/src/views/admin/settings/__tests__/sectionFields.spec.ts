import { describe, expect, it } from 'vitest'
import type { UpdateSettingsRequest } from '@/api/admin/settings'
import { applySectionResponse, pickSectionPayload, SETTINGS_SECTION_FIELDS, type SettingsSection } from '../sectionFields'

describe('settings form ownership', () => {
  it('keeps independent sections disjoint', () => {
    const fields = Object.values(SETTINGS_SECTION_FIELDS).flatMap(section => [...section])
    expect(new Set(fields).size).toBe(fields.length)
  })

  it('submits only fields owned by the current section', () => {
    const shared = {
      site_name: 'Example', frontend_url: 'https://example.invalid', payment_min_amount: 5, smtp_port: 587,
      auth_source_default_email_balance: 10, auth_source_default_email_subscriptions: [],
      auth_source_default_unknown_balance: 50, ops_query_mode_default: 'auto', ops_realtime_monitoring_enabled: true,
      ops_metrics_interval_seconds: 120, bonus_balance_default_validity_days: 30, payment_balance_recharge_multiplier: 1,
    } as UpdateSettingsRequest
    const select = (section: SettingsSection) => pickSectionPayload(shared, section)
    expect(select('platform')).toEqual({ site_name: 'Example' })
    expect(select('access')).toEqual({ frontend_url: shared.frontend_url, auth_source_default_email_balance: 10 })
    expect(select('payment')).toEqual({ payment_min_amount: 5 })
    expect(select('operations')).toEqual({ smtp_port: 587 })
  })

  it('keeps unrelated drafts and unknown legacy values out of rehydration', () => {
    const form = { site_name: 'My draft', smtp_host: 'initial', smtp_password_configured: false }
    applySectionResponse(form, {
      site_name: 'Remote', smtp_host: null, smtp_password_configured: true, ops_query_mode_default: 'raw',
    }, 'operations')
    expect(form).toEqual({ site_name: 'My draft', smtp_host: 'initial', smtp_password_configured: true })
    applySectionResponse(form, { site_name: 'Remote', ops_query_mode_default: 'raw' })
    expect(form).toEqual({ site_name: 'Remote', smtp_host: 'initial', smtp_password_configured: true })
  })
})
