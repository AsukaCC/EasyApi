import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { PlatformQuotaItem, PlatformQuotaPlatform } from '@/api/admin/users'
import { formatPointAmount, formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('UserPlatformQuotaCell', ['quotas'], [], [], (ctx) => {
  const props = ctx.inputs<{ quotas?: PlatformQuotaItem[] }>()
  const { t } = useI18n()

  const PLATFORM_ORDER: PlatformQuotaPlatform[] = [
    'anthropic',
    'openai',
    'gemini',
    'antigravity',
    'grok',
    'typesafe',
  ]

  // 仅展示「至少一档限额非空」的平台（配额列，非用量列）
  const configured = computed(() => {
    if (!props.quotas) return []
    return props.quotas
      .filter(
        (q) =>
          limitPoints(q, 'daily') != null ||
          limitPoints(q, 'weekly') != null ||
          limitPoints(q, 'monthly') != null,
      )
      .slice()
      .sort((a, b) => PLATFORM_ORDER.indexOf(a.platform) - PLATFORM_ORDER.indexOf(b.platform))
  })

  type QuotaWindow = 'daily' | 'weekly' | 'monthly'

  function usagePoints(row: PlatformQuotaItem, window: QuotaWindow): number {
    return row[`${window}_usage_points`] ?? row[`${window}_usage_usd`] ?? 0
  }

  function limitPoints(row: PlatformQuotaItem, window: QuotaWindow): number | null {
    return row[`${window}_limit_points`] ?? row[`${window}_limit_usd`] ?? null
  }

  function fmtRange(used: number, limit: number | null): string {
    return limit == null
      ? `${formatPointAmount(used)} / —`
      : `${formatPointAmount(used)} / ${formatPoints(limit)}`
  }

  const $ = ui.bindings({ props, t, configured, fmtRange, usagePoints, limitPoints })
  return () =>
    $.props.quotas === undefined ? (
      <span className="components-user-user-platform-quota-cell__text">{'…'}</span>
    ) : $.configured.length === 0 ? (
      <span className="components-user-user-platform-quota-cell__text">
        {ui.text($.t('admin.users.platformQuota.cellNotConfigured'))}
      </span>
    ) : (
      <div className="components-user-user-platform-quota-cell__panel">
        {ui.list($.configured, (row) => (
          <div key={row.platform} className="components-user-user-platform-quota-cell__panel-2">
            {
              <span className="components-user-user-platform-quota-cell__text-2">
                {ui.text(row.platform)}
              </span>
            }
            {
              <span className="components-user-user-platform-quota-cell__text-3">
                {ui.text($.t('admin.users.platformQuota.windowDaily'))}{' '}
                {
                  <span className="components-user-user-platform-quota-cell__text-4">
                    {ui.text($.fmtRange($.usagePoints(row, 'daily'), $.limitPoints(row, 'daily')))}
                  </span>
                }
              </span>
            }
            {
              <span className="components-user-user-platform-quota-cell__text-3">
                {ui.text($.t('admin.users.platformQuota.windowWeekly'))}{' '}
                {
                  <span className="components-user-user-platform-quota-cell__text-4">
                    {ui.text($.fmtRange($.usagePoints(row, 'weekly'), $.limitPoints(row, 'weekly')))}
                  </span>
                }
              </span>
            }
            {
              <span className="components-user-user-platform-quota-cell__text-3">
                {ui.text($.t('admin.users.platformQuota.windowMonthly'))}{' '}
                {
                  <span className="components-user-user-platform-quota-cell__text-4">
                    {ui.text($.fmtRange($.usagePoints(row, 'monthly'), $.limitPoints(row, 'monthly')))}
                  </span>
                }
              </span>
            }
          </div>
        ))}
      </div>
    )
})
