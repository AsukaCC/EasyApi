import { describe, expect, it } from 'vitest'
import { ensureRouteMessages, i18n, initI18n } from '../index'
import en from '../locales/en'
import zh from '../locales/zh'

describe('i18n route namespaces', () => {
  it.each(['zh', 'en'] as const)('loads shared filters and charts on a direct personal usage visit in %s', async locale => {
    i18n.global.locale.value = locale
    await ensureRouteMessages('/usage', locale)
    const messages = locale === 'en' ? en : zh
    expect(i18n.global.t('admin.dashboard.timeRange')).toBe(messages.admin.dashboard.timeRange)
    expect(i18n.global.t('admin.usage.allModels')).toBe(messages.admin.usage.allModels)
    expect(i18n.global.t('common.filterConditions')).toBe(messages.common.filterConditions)
    expect(i18n.global.t('usage.statistics')).toBe(messages.usage.statistics)
  })

  it('nests admin locale modules under the admin key', async () => {
    i18n.global.locale.value = 'en'
    await initI18n()
    await ensureRouteMessages('/admin/dashboard', 'en')
    expect(i18n.global.t('admin.dashboard.title')).toBe('Admin Dashboard')
  })

  it.each(['en', 'zh'] as const)('loads all route namespaces for %s', async (locale) => {
    i18n.global.locale.value = locale
    await ensureRouteMessages('/admin/gateway/traffic', locale)
    const messages = locale === 'en' ? en : zh
    expect(i18n.global.t('gatewayTraffic.sections.records')).toBe(messages.gatewayTraffic.sections.records)
    expect(i18n.global.t('gatewayTraffic.tabs.billing')).toBe(messages.gatewayTraffic.tabs.billing)
    expect(i18n.global.t('admin.usage.cleanup.title')).toBe(messages.admin.usage.cleanup.title)
    await ensureRouteMessages('/admin/settings', locale)
    await ensureRouteMessages('/channel-monitor', locale)
    expect(i18n.global.getLocaleMessage(locale)).toEqual(locale === 'en' ? en : zh)
    expect(i18n.global.t('adminAccessKeys.title')).toBe((locale === 'en' ? en : zh).adminAccessKeys.title)
  })
})
