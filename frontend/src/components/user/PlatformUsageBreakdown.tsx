import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import type { PlatformUsage } from '@/api/admin/dashboard'
import { formatPointAmount, formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('PlatformUsageBreakdown', ['today', 'total', 'byPlatform'], [], [], (ctx) => {
  const props = ctx.inputs<{
    today: number
    total: number
    byPlatform?: PlatformUsage[]
  }>()

  const { t } = useI18n()

  // 与 UserDashboardStats 保持一致：把"总值 - 各平台之和"的差作为"其他"行展示，
  // 避免 tooltip 内各平台费用加总与列首总值对不上。
  const OTHER_THRESHOLD = 0.0001

  interface BreakdownRow {
    platform: string
    today_actual_cost: number
    total_actual_cost: number
    isOther?: boolean
  }

  const sortedBreakdown = computed<BreakdownRow[]>(() => {
    const list = props.byPlatform ?? []
    const rows: BreakdownRow[] = [...list]
      .sort((a, b) => b.total_actual_cost - a.total_actual_cost)
      .map((p) => ({ ...p }))

    const sumTotal = rows.reduce((s, r) => s + r.total_actual_cost, 0)
    const sumToday = rows.reduce((s, r) => s + r.today_actual_cost, 0)
    const diffTotal = Math.max(0, props.total - sumTotal)
    const diffToday = Math.max(0, props.today - sumToday)
    if (diffTotal > OTHER_THRESHOLD || diffToday > OTHER_THRESHOLD) {
      rows.push({
        platform: '__other__',
        today_actual_cost: diffToday,
        total_actual_cost: diffTotal,
        isOther: true,
      })
    }
    return rows
  })

  const hasBreakdown = computed(() => sortedBreakdown.value.length > 0)

  const PLATFORM_LABELS: Record<string, string> = {
    typesafe: 'TypeSafe / Jev',
    anthropic: 'Claude',
    openai: 'OpenAI',
  }

  function platformLabel(platform: string): string {
    return PLATFORM_LABELS[platform] ?? platform
  }

  const $ = ui.bindings({ t, formatPoints, hasBreakdown, sortedBreakdown, platformLabel, formatPointAmount })
  return () => (
    <div className="components-user-platform-usage-breakdown__panel">
      {
        <div className="components-user-platform-usage-breakdown__panel-2">
          {
            <span className="components-user-platform-usage-breakdown__text">
              {ui.text($.t('admin.users.today'))}
              {':'}
            </span>
          }
          {
            <span className="components-user-platform-usage-breakdown__text-2">
              {ui.text($.formatPoints(ctx.props.today))}
            </span>
          }
          {$.hasBreakdown ? (
            <Icon
              {...ui.props({
                name: 'infoCircle',
                size: 'xs',
                className: 'components-user-platform-usage-breakdown__icon',
              })}
            />
          ) : null}
        </div>
      }
      {
        <div className="components-user-platform-usage-breakdown__panel-3">
          {
            <span className="components-user-platform-usage-breakdown__text">
              {ui.text($.t('admin.users.total'))}
              {':'}
            </span>
          }
          {
            <span className="components-user-platform-usage-breakdown__text-2">
              {ui.text($.formatPoints(ctx.props.total))}
            </span>
          }
        </div>
      }
      {$.hasBreakdown ? (
        <div className="components-user-platform-usage-breakdown__panel-4">
          {
            <div className="components-user-platform-usage-breakdown__panel-5">
              {<span>{ui.text($.t('admin.users.platformBreakdown'))}</span>}
              {
                <span className="components-user-platform-usage-breakdown__text-3">
                  {ui.text($.t('admin.users.today'))}
                  {' / '}
                  {ui.text($.t('admin.users.total'))}
                </span>
              }
            </div>
          }
          {ui.list($.sortedBreakdown, (item) => (
            <div
              key={item.platform}
              {...ui.dom({
                className: [
                  'components-user-platform-usage-breakdown__panel-6',
                  {
                    'components-user-platform-usage-breakdown__panel-7': item.isOther,
                  },
                ],
              })}
            >
              {
                <span className="components-user-platform-usage-breakdown__text-4">
                  {ui.text(item.isOther ? $.t('admin.users.platformOther') : $.platformLabel(item.platform))}
                </span>
              }
              {
                <span className="components-user-platform-usage-breakdown__text-3">
                  {ui.text($.formatPointAmount(item.today_actual_cost))}{' '}
                  {<span className="components-user-platform-usage-breakdown__text-5">{'/'}</span>}{' '}
                  {ui.text($.formatPoints(item.total_actual_cost))}
                </span>
              }
            </div>
          ))}
        </div>
      ) : null}
    </div>
  )
})
