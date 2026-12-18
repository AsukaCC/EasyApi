import { computed } from '@/ui/state'
import { formatDateValue } from '@/utils/datetime'
import { useI18n } from '@/i18n'
import type { MonitorQuotaSnapshot, MonitorQuotaTier } from '@/api/admin/channelMonitor'

import * as ui from '@/ui/view'

export default ui.view('MonitorQuotaView', ['snapshot'], [], [], (ctx) => {
  /**
   * 配额快照渲染（管理端监控列表/运行结果 + 用户端监控卡片共用）。
   * 展示形态对齐账号管理侧的用量视图（CNProviderQuotaCell：同阈值配色、
   * 同倒计时格式）；tier 的 Window/Label 是后端约定的机器 token，
   * 已知 token 走 i18n，未知 token 原样展示（前向兼容）。
   */
  const props = ctx.inputs<{
    snapshot?: MonitorQuotaSnapshot | null
  }>()

  const { t, te } = useI18n()

  interface QuotaTierRow {
    key: string
    label: string
    title: string
    tier: MonitorQuotaTier
  }

  // 已知的 window/label 机器 token → i18n key（monitorCommon.quota.*）。
  const windowI18nKeys: Record<string, string> = {
    '5h': 'monitorCommon.quota.windows.5h',
    '7d': 'monitorCommon.quota.windows.7d',
    '7d-sonnet': 'monitorCommon.quota.windows.7dSonnet',
    '7d-fable': 'monitorCommon.quota.windows.7dFable',
    weekly: 'monitorCommon.quota.windows.weekly',
    daily: 'monitorCommon.quota.windows.daily',
    '30d': 'monitorCommon.quota.windows.30d',
    total: 'monitorCommon.quota.windows.total',
  }

  const labelI18nKeys: Record<string, string> = {
    requests: 'monitorCommon.quota.labels.requests',
    tokens: 'monitorCommon.quota.labels.tokens',
    shared: 'monitorCommon.quota.labels.shared',
    pro: 'monitorCommon.quota.labels.pro',
    flash: 'monitorCommon.quota.labels.flash',
  }

  function windowLabel(window: string): string {
    const key = windowI18nKeys[window]
    return key && te(key) ? t(key) : window
  }

  function tierLabel(tier: MonitorQuotaTier): string {
    const window = windowLabel(tier.window)
    if (!tier.label) return window
    const labelKey = labelI18nKeys[tier.label]
    const label = labelKey && te(labelKey) ? t(labelKey) : tier.label
    return `${label}/${window}`
  }

  const tierRows = computed<QuotaTierRow[]>(() =>
    (props.snapshot?.tiers || []).map((tier, idx) => ({
      key: `${tier.window}-${tier.label || ''}-${idx}`,
      label: tierLabel(tier),
      title: tierLabel(tier),
      tier,
    })),
  )

  const balanceRows = computed(() => {
    const snapshot = props.snapshot
    if (!snapshot) return []
    if (snapshot.balances?.length) return snapshot.balances
    if (snapshot.balance != null) {
      return [{ currency: snapshot.currency || '?', balance: snapshot.balance }]
    }
    return []
  })

  const truncatedError = computed(() => {
    const error = props.snapshot?.error || t('monitorCommon.quota.unavailable')
    return error.length > 48 ? `${error.slice(0, 48)}…` : error
  })

  const utilizationColor = (pct: number) => {
    if (pct >= 90) return 'status-fill--danger'
    if (pct >= 75) return 'status-fill--warning'
    return 'status-fill--success'
  }

  const utilizationTextColor = (pct: number) => {
    if (pct >= 90) return 'components-common-monitor-quota-view__text-6'
    if (pct >= 75) return 'components-common-monitor-quota-view__state'
    return 'components-common-monitor-quota-view__state-2'
  }

  // 重置时间相对/绝对简短显示（与账号页一致）。
  const formatReset = (iso: string) => {
    const d = new Date(iso)
    if (isNaN(d.getTime())) return iso
    const now = Date.now()
    const diffMs = d.getTime() - now
    if (diffMs <= 0) return t('monitorCommon.quota.resetSoon')
    if (diffMs < 3_600_000) return `${Math.max(1, Math.round(diffMs / 60_000))}m`
    const hours = Math.round(diffMs / 3_600_000)
    if (hours < 48) return `${hours}h`
    return formatDateValue(d, 'MM-DD')
  }

  const $ = ui.bindings({
    tierRows,
    utilizationColor,
    utilizationTextColor,
    formatReset,
    balanceRows,
    truncatedError,
  })
  return () =>
    ctx.props.snapshot ? (
      <div className="components-common-monitor-quota-view__panel" data-testid="monitor-quota-view">
        {ctx.props.snapshot.plan_level ? (
          <div className="components-common-monitor-quota-view__panel-2">
            {
              <span className="components-common-monitor-quota-view__text">
                {ui.text(ctx.props.snapshot.plan_level)}
              </span>
            }
          </div>
        ) : null}
        {ctx.props.snapshot.success && $.tierRows.length ? (
          <div className="components-common-monitor-quota-view__panel">
            {ui.list($.tierRows, (row) => (
              <div key={row.key} className="components-common-monitor-quota-view__panel-3">
                {
                  <span
                    {...ui.dom({
                      className: 'components-common-monitor-quota-view__text-2',
                      title: row.title,
                    })}
                  >
                    {ui.text(row.label)}
                  </span>
                }
                {
                  <div className="components-common-monitor-quota-view__panel-4">
                    {
                      <div
                        {...ui.dom({
                          className: [
                            'components-common-monitor-quota-view__panel-5',
                            $.utilizationColor(row.tier.used_percent),
                          ],
                          style: {
                            width: `${Math.min(100, Math.max(0, row.tier.used_percent))}%`,
                          },
                        })}
                      />
                    }
                  </div>
                }
                {
                  <span
                    {...ui.dom({
                      className: [
                        'components-common-monitor-quota-view__text-4',
                        $.utilizationTextColor(row.tier.used_percent),
                      ],
                    })}
                  >
                    {ui.text(Math.round(row.tier.used_percent))}
                    {'% '}
                  </span>
                }
                {row.tier.reset_at ? (
                  <span
                    {...ui.dom({
                      className: 'components-common-monitor-quota-view__text-3',
                      title: row.tier.reset_at,
                    })}
                  >
                    {' · '}
                    {ui.text($.formatReset(row.tier.reset_at))}
                  </span>
                ) : null}
              </div>
            ))}
          </div>
        ) : null}
        {ctx.props.snapshot.success && $.balanceRows.length ? (
          <div className="components-common-monitor-quota-view__panel-6">
            {ui.list($.balanceRows, (b) => (
              <span
                key={b.currency}
                {...ui.dom({
                  className: [
                    'components-common-monitor-quota-view__text-5',
                    b.balance <= 0
                      ? 'components-common-monitor-quota-view__text-6'
                      : 'components-common-monitor-quota-view__text-7',
                  ],
                })}
              >
                {ui.text(b.balance.toFixed(2))} {ui.text(b.currency)}
              </span>
            ))}
          </div>
        ) : null}
        {!ctx.props.snapshot.success ? (
          <div
            {...ui.dom({
              className: 'components-common-monitor-quota-view__panel-7',
              title: ctx.props.snapshot.error,
              'data-testid': 'monitor-quota-error',
            })}
          >
            {ui.text($.truncatedError)}
          </div>
        ) : null}
      </div>
    ) : null
})
