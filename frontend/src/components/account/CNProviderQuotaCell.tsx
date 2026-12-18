import { LiquidButton } from '@/components/liquid'
import { computed, onMounted, ref, watch } from '@/ui/state'
import { formatDateValue } from '@/utils/datetime'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type { CNProviderQuotaProbeResult } from '@/api/admin/cnProviders'
import type { Account } from '@/types'
import { platformTextClass } from '@/utils/platformColors'
import { cnQuotaCellVisible } from './credentialsBuilder'

import * as ui from '@/ui/view'

export default ui.view('CNProviderQuotaCell', ['account'], [], [], (ctx) => {
  const props = ctx.inputs<{
    account: Account
  }>()

  const { t } = useI18n()

  const readMode = (): string => {
    const mode = props.account.credentials?.account_mode
    return typeof mode === 'string' ? mode : ''
  }

  const visible = computed(() => cnQuotaCellVisible(props.account.platform, readMode()))

  const loading = ref(false)
  const error = ref<string | null>(null)
  const probeData = ref<CNProviderQuotaProbeResult | null>(null)
  let probeGeneration = 0

  // 后端周期任务/手动探测写入的 extra 快照键（<provider>_ 前缀，与后端
  // cnQuotaExtraUpdates 对齐）。页面加载即有数据，无需等待探测。
  const SNAPSHOT_STALE_MS = 15 * 60 * 1000

  // 自动探测去抖窗口与最近一次自动探测时间（模块级，跨实例共享）。
  const AUTO_PROBE_DEBOUNCE_MS = 5 * 60 * 1000
  const lastAutoProbeAt = new Map<string, number>()

  const readExtraNumber = (key: string): number | null => {
    const v = (props.account.extra as Record<string, unknown> | undefined)?.[key]
    return typeof v === 'number' && Number.isFinite(v) ? v : null
  }

  const readExtraString = (key: string): string => {
    const v = (props.account.extra as Record<string, unknown> | undefined)?.[key]
    return typeof v === 'string' ? v : ''
  }

  // 从持久化快照构造展示数据（缺少 5h/weekly 两档键时返回 null）。
  const snapshotData = computed<CNProviderQuotaProbeResult | null>(() => {
    const platform = props.account.platform
    const used5h = readExtraNumber(`${platform}_5h_used_percent`)
    const usedWeekly = readExtraNumber(`${platform}_weekly_used_percent`)
    const usedMonthly = ['opencode_go', 'kimi'].includes(platform)
      ? readExtraNumber(`${platform}_monthly_used_percent`)
      : null
    if (used5h == null && usedWeekly == null && usedMonthly == null) return null
    const tiers: CNProviderQuotaProbeResult['tiers'] = []
    if (usedMonthly != null)
      tiers.push({
        window: 'monthly',
        used_percent: usedMonthly,
        reset_at: readExtraString(`${platform}_monthly_reset_at`) || undefined,
      })
    if (used5h != null) {
      tiers.push({
        window: '5h',
        used_percent: used5h,
        reset_at: readExtraString(`${platform}_5h_reset_at`) || undefined,
      })
    }
    if (usedWeekly != null) {
      tiers.push({
        window: 'weekly',
        used_percent: usedWeekly,
        reset_at: readExtraString(`${platform}_weekly_reset_at`) || undefined,
      })
    }
    return { success: true, tiers } as CNProviderQuotaProbeResult
  })

  const data = computed(() => probeData.value ?? snapshotData.value)

  // A list refresh replaces account.extra even when its quota snapshot is
  // unchanged. Keep a manual probe until the quota values or snapshot version
  // actually change, rather than reverting it on unrelated account updates.
  watch(
    [snapshotData, () => readExtraString(`${props.account.platform}_usage_updated_at`)],
    (next, previous) => {
      if (JSON.stringify(next) !== JSON.stringify(previous)) probeData.value = null
    },
  )

  // 快照是否过期（无更新时间或超过 staleness 窗口）→ 挂载时需要自动探测。
  const snapshotIsStale = computed(() => {
    const updatedAt = readExtraString(`${props.account.platform}_usage_updated_at`)
    if (!updatedAt) return true
    const ts = new Date(updatedAt).getTime()
    return Number.isNaN(ts) || Date.now() - ts > SNAPSHOT_STALE_MS
  })

  // 挂载时：先用持久化快照渲染；快照缺失或过期再自动探测一次（失败显示错误，
  // 避免静默失败导致单元格空白无提示）。
  onMounted(() => {
    if (!visible.value) return
    if (!snapshotIsStale.value) return
    // 模块级去抖：列表页每行一个实例，翻页/筛选/刷新会重复挂载；同一账号
    // 短时间内已自动探测过则跳过，避免对上游形成探测风暴。
    const last = lastAutoProbeAt.get(props.account.id) ?? 0
    if (Date.now() - last < AUTO_PROBE_DEBOUNCE_MS) return
    lastAutoProbeAt.set(props.account.id, Date.now())
    handleProbe()
  })

  const extractErrorMessage = (e: unknown): string => {
    const err = e as {
      message?: string
      reason?: string
      response?: { data?: { message?: string; error?: string } }
    }
    return (
      err?.message ||
      err?.reason ||
      err?.response?.data?.message ||
      err?.response?.data?.error ||
      t('common.error')
    )
  }

  const truncatedError = computed(() => {
    if (!error.value) return ''
    return error.value.length > 80 ? `${error.value.slice(0, 80)}...` : error.value
  })

  const windowLabel = (window: string) =>
    window === 'monthly'
      ? t('admin.accounts.opencode.monthly')
      : window === 'weekly'
        ? t('admin.accounts.cnProviders.windowWeekly')
        : t('admin.accounts.cnProviders.window5h')

  const utilizationColor = (pct: number) => {
    if (pct >= 90) return 'status-fill--danger'
    if (pct >= 75) return 'status-fill--warning'
    return 'status-fill--success'
  }

  const utilizationTextColor = (pct: number) => {
    if (pct >= 90) return 'components-account-cnprovider-quota-cell__state'
    if (pct >= 75) return 'components-account-cnprovider-quota-cell__state-2'
    return 'components-account-cnprovider-quota-cell__state-3'
  }

  // 重置时间相对/绝对简短显示。
  const formatReset = (iso: string) => {
    const d = new Date(iso)
    if (isNaN(d.getTime())) return iso
    const now = Date.now()
    const diffMs = d.getTime() - now
    if (diffMs <= 0) return t('admin.accounts.cnProviders.resetSoon')
    if (diffMs < 3_600_000) return `${Math.max(1, Math.round(diffMs / 60_000))}m`
    const hours = Math.round(diffMs / 3_600_000)
    if (hours < 48) return `${hours}h`
    return formatDateValue(d, 'MM-DD')
  }

  const handleProbe = async () => {
    if (loading.value) return
    const generation = ++probeGeneration
    const accountID = props.account.id
    loading.value = true
    error.value = null
    try {
      const result = await adminAPI.cnProviders.queryQuota(accountID)
      if (generation !== probeGeneration) return
      // 失败时保留已渲染的快照条形图（仅显示错误行），成功才覆盖。
      if (result.success) {
        probeData.value = result
      } else {
        error.value = result.error || t('common.error')
      }
    } catch (e) {
      if (generation === probeGeneration) error.value = extractErrorMessage(e)
    } finally {
      if (generation === probeGeneration) loading.value = false
    }
  }

  watch([() => props.account.id, () => props.account.platform], () => {
    probeGeneration++
    probeData.value = null
    error.value = null
    loading.value = false
  })

  const $ = ui.bindings({
    platformTextClass,
    loading,
    t,
    handleProbe,
    data,
    windowLabel,
    utilizationColor,
    utilizationTextColor,
    formatReset,
    error,
    truncatedError,
    visible,
  })
  return () =>
    $.visible ? (
      <div className="components-account-cnprovider-quota-cell__panel">
        {
          <div className="components-account-cnprovider-quota-cell__panel-2">
            {
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: [
                    'components-account-cnprovider-quota-cell__action',
                    $.platformTextClass(ctx.props.account.platform),
                  ],
                  disabled: $.loading,
                  title: $.t('admin.accounts.cnProviders.probeTooltip'),
                  onClick: () => {
                    $.handleProbe()
                  },
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: [
                        'components-account-cnprovider-quota-cell__icon',
                        {
                          'components-account-cnprovider-quota-cell__icon-2': $.loading,
                        },
                      ],
                      fill: 'none',
                      stroke: 'currentColor',
                      viewBox: '0 0 24 24',
                    })}
                  >
                    {
                      <path
                        {...ui.dom({
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                          strokeWidth: '2',
                          d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.t('admin.accounts.cnProviders.window5h'))}
                {'/'}
                {ui.text($.t('admin.accounts.cnProviders.windowWeekly'))}
              </LiquidButton>
            }
          </div>
        }
        {$.data?.success && $.data.tiers?.length ? (
          <div className="components-account-cnprovider-quota-cell__panel">
            {ui.list($.data.tiers, (tier) => (
              <div key={tier.window} className="components-account-cnprovider-quota-cell__panel-3">
                {
                  <span className="components-account-cnprovider-quota-cell__text">
                    {ui.text($.windowLabel(tier.window))}
                  </span>
                }
                {
                  <div className="components-account-cnprovider-quota-cell__panel-4">
                    {
                      <div
                        {...ui.dom({
                          className: [
                            'components-account-cnprovider-quota-cell__panel-5',
                            $.utilizationColor(tier.used_percent),
                          ],
                          style: {
                            width: `${Math.min(100, Math.max(0, tier.used_percent))}%`,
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
                        'components-account-cnprovider-quota-cell__text-3',
                        $.utilizationTextColor(tier.used_percent),
                      ],
                    })}
                  >
                    {ui.text(Math.round(tier.used_percent))}
                    {'% '}
                  </span>
                }
                {tier.reset_at ? (
                  <span
                    {...ui.dom({
                      className: 'components-account-cnprovider-quota-cell__text-2',
                      title: tier.reset_at,
                    })}
                  >
                    {' · '}
                    {ui.text($.formatReset(tier.reset_at))}
                  </span>
                ) : null}
              </div>
            ))}
          </div>
        ) : null}
        {$.error ? (
          <div
            {...ui.dom({ className: 'components-account-cnprovider-quota-cell__panel-6', title: $.error })}
          >
            {ui.text($.truncatedError)}
          </div>
        ) : null}
      </div>
    ) : null
})
