import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import DateTimePicker from '@/components/common/DateTimePicker'
import { computed, onBeforeUnmount, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import LoadingState from '@/components/common/LoadingState'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import { adminAPI } from '@/api/admin'
import { extractApiErrorMessage } from '@/utils/apiError'
import { formatDateTime, formatNumber, formatPoints, formatUSD } from '@/utils/format'
import { useThemeColors } from '@/composables/useThemeColors'
import type {
  AccountPlatform,
  AccountProfitDailyRecord,
  AccountProfitListItem,
  AccountProfitPeriod,
  AccountProfitResponse,
} from '@/types'
import type { D3ChartData, D3ChartOptions, D3LineTooltipItem } from '@/components/charts/d3/chartTypes'
import './AccountProfitModal.css'

import * as ui from '@/ui/view'

export default ui.view('AccountProfitModal', ['show', 'account'], ['onClose'], ['show'], (ctx) => {
  type ProfitRange = '7d' | '30d' | '90d' | 'all' | 'custom'

  const props = ctx.inputs<{ show: boolean; account: AccountProfitListItem | null }>()
  const emit = ctx.events<{ (e: 'close'): void }>()
  const { t } = useI18n()
  const themeColors = useThemeColors()
  const loading = ref(false)
  const error = ref('')
  const stats = ref<AccountProfitResponse | null>(null)
  const historyRows = ref<AccountProfitDailyRecord[]>([])
  const historyPage = ref(1)
  const selectedRange = ref<ProfitRange>('30d')
  const customFrom = ref('')
  const customTo = ref('')
  let loadRequestId = 0
  let activeController: AbortController | null = null

  const rangeOptions = computed(() => [
    { value: '7d' as const, label: t('admin.accounts.profit.range7d') },
    { value: '30d' as const, label: t('admin.accounts.profit.range30d') },
    { value: '90d' as const, label: t('admin.accounts.profit.range90d') },
    { value: 'all' as const, label: t('admin.accounts.profit.rangeAll') },
    { value: 'custom' as const, label: t('admin.accounts.profit.rangeCustom') },
  ])

  const customRangeValid = computed(() =>
    Boolean(customFrom.value && customTo.value && customFrom.value <= customTo.value),
  )

  const periods = computed<Array<{ key: string; label: string; value: AccountProfitPeriod }>>(() => {
    const current = stats.value
    if (!current) return []
    return [
      { key: 'period_7d', label: t('admin.accounts.profit.period7d'), value: current.period_7d },
      { key: 'period_30d', label: t('admin.accounts.profit.period30d'), value: current.period_30d },
      { key: 'lifetime', label: t('admin.accounts.profit.lifetime'), value: current.lifetime },
    ]
  })

  const chartRows = computed(() => [...historyRows.value].sort((a, b) => a.date.localeCompare(b.date)))
  const moneyChartData = computed<D3ChartData>(() => ({
    labels: chartRows.value.map((row) => row.date),
    datasets: [
      {
        label: t('admin.accounts.profit.revenuePoints'),
        data: chartRows.value.map((row) => row.revenue_points),
        borderColor: '#218739',
        backgroundColor: '#21873918',
        fill: true,
        tension: 0.25,
        pointRadius: 2,
      },
      {
        label: t('admin.accounts.profit.upstreamCost'),
        data: chartRows.value.map((row) => row.cost_usd),
        borderColor: '#b45309',
        backgroundColor: '#b4530912',
        fill: false,
        tension: 0.25,
        pointRadius: 2,
      },
      {
        label: t('admin.accounts.profit.profit'),
        data: chartRows.value.map((row) => row.profit_points),
        borderColor: '#2563eb',
        backgroundColor: '#2563eb12',
        fill: false,
        tension: 0.25,
        pointRadius: 2,
      },
    ],
  }))
  const usageChartData = computed<D3ChartData>(() => ({
    labels: chartRows.value.map((row) => row.date),
    datasets: [
      {
        label: t('admin.accounts.profit.tokens'),
        data: chartRows.value.map((row) => row.tokens),
        borderColor: '#7c3aed',
        backgroundColor: '#7c3aed12',
        fill: true,
        tension: 0.25,
        pointRadius: 2,
      },
      {
        label: t('admin.accounts.profit.requests'),
        data: chartRows.value.map((row) => row.requests),
        borderColor: '#0891b2',
        backgroundColor: '#0891b212',
        fill: false,
        tension: 0.25,
        pointRadius: 2,
        yAxisID: 'count',
      },
    ],
  }))

  const baseChartOptions = computed<D3ChartOptions>(() => ({
    scales: {
      x: {
        grid: { color: themeColors.value.grid },
        ticks: { color: themeColors.value.textTertiary, maxTicksLimit: 10 },
      },
      y: {
        grid: { color: themeColors.value.grid },
        ticks: {
          color: themeColors.value.textTertiary,
          callback: (value: string | number) => formatNumber(Number(value)),
        },
      },
    },
    plugins: {
      legend: {
        position: 'top',
        labels: { color: themeColors.value.textTertiary, font: { size: 11 }, padding: 12 },
      },
      tooltip: {
        callbacks: {
          title: (items: D3LineTooltipItem[]) => items[0]?.label || '',
          label: (item: D3LineTooltipItem) => {
            const row = chartRows.value[item.dataIndex]
            if (!row) return `${item.dataset.label}: ${formatNumber(Number(item.parsed.y ?? 0))}`
            if (item.dataset.label === t('admin.accounts.profit.upstreamCost'))
              return `${item.dataset.label}: ${formatUSD(row.cost_usd)}`
            if (item.dataset.label === t('admin.accounts.profit.revenuePoints'))
              return `${item.dataset.label}: ${formatPoints(row.revenue_points)}`
            if (item.dataset.label === t('admin.accounts.profit.profit'))
              return `${item.dataset.label}: ${formatPoints(row.profit_points)}`
            if (item.dataset.label === t('admin.accounts.profit.tokens'))
              return `${item.dataset.label}: ${formatNumber(row.tokens)}`
            return `${item.dataset.label}: ${formatNumber(row.requests)}`
          },
          footer: (items: D3LineTooltipItem[]) => {
            const row = chartRows.value[items[0]?.dataIndex ?? -1]
            return row
              ? `${t('admin.accounts.profit.tokens')}: ${formatNumber(row.tokens)} | ${t('admin.accounts.profit.requests')}: ${formatNumber(row.requests)}`
              : ''
          },
        },
      },
    },
  }))
  const moneyChartOptions = computed(() => baseChartOptions.value)
  const usageChartOptions = computed<D3ChartOptions>(() => {
    const baseOptions = baseChartOptions.value
    const baseScales = (baseOptions.scales as Record<string, unknown> | undefined) ?? {}
    return {
      ...baseOptions,
      scales: {
        ...baseScales,
        count: {
          position: 'right',
          grid: { drawOnChartArea: false },
          ticks: { color: '#0891b2', callback: (value: string | number) => formatNumber(Number(value)) },
        },
      },
    }
  })

  function dateOnly(date: Date) {
    return formatDateValue(date, 'YYYY-MM-DD')
  }

  function rangeFrom(): string | undefined {
    if (selectedRange.value === 'all') {
      return props.account ? dateOnly(new Date(props.account.created_at)) : undefined
    }
    if (selectedRange.value === 'custom') return customFrom.value || undefined
    const days = selectedRange.value === '7d' ? 7 : selectedRange.value === '90d' ? 90 : 30
    const date = new Date()
    date.setDate(date.getDate() - days + 1)
    return dateOnly(date)
  }

  function rangeTo(): string | undefined {
    return selectedRange.value === 'custom' ? customTo.value || undefined : undefined
  }

  async function load(page = 1) {
    if (!props.account) return

    if (loading.value) return
    if (page > 1 && (!stats.value?.has_more || page !== historyPage.value + 1)) return

    activeController?.abort()
    const controller = new AbortController()
    activeController = controller
    const requestId = ++loadRequestId
    const accountId = props.account.id
    loading.value = true
    error.value = ''
    try {
      const response = await adminAPI.accounts.getProfit(
        accountId,
        {
          from: rangeFrom(),
          to: rangeTo(),
          page,
          page_size: 100,
        },
        { signal: controller.signal },
      )

      if (
        requestId !== loadRequestId ||
        controller.signal.aborted ||
        !props.show ||
        props.account?.id !== accountId
      )
        return

      const existingDates = new Set(page === 1 ? [] : historyRows.value.map((row) => row.date))
      const newRows = response.history.filter((row) => !existingDates.has(row.date))
      const mergedRows = page === 1 ? response.history : [...historyRows.value, ...newRows]
      const hasProgress = page === 1 || newRows.length > 0

      stats.value = hasProgress ? response : { ...response, has_more: false }
      historyRows.value = mergedRows
      historyPage.value = page
    } catch (err) {
      if (requestId !== loadRequestId || controller.signal.aborted) return
      error.value = extractApiErrorMessage(err, t('admin.accounts.profit.loadFailed'))
    } finally {
      if (requestId === loadRequestId) {
        loading.value = false
        activeController = null
      }
    }
  }

  function loadMore() {
    if (loading.value || !stats.value?.has_more) return
    void load(historyPage.value + 1)
  }

  function platformLabel(value: AccountPlatform) {
    return t(`admin.accounts.platforms.${value}`)
  }

  function formatDate(value: string) {
    return formatDateTime(value, { year: 'numeric', month: '2-digit', day: '2-digit' })
  }

  function formatExpiry(timestamp?: number | null) {
    return timestamp
      ? formatDateTime(new Date(timestamp * 1000), { year: 'numeric', month: '2-digit', day: '2-digit' })
      : t('admin.accounts.profit.noExpiry')
  }

  watch(
    [() => props.show, () => props.account?.id, selectedRange, customFrom, customTo],
    ([visible]) => {
      if (!visible) {
        activeController?.abort()
        loadRequestId += 1
        loading.value = false
        return
      }
      if (selectedRange.value === 'custom' && !customRangeValid.value) {
        activeController?.abort()
        loadRequestId += 1
        stats.value = null
        historyRows.value = []
        historyPage.value = 1
        error.value = ''
        return
      }
      activeController?.abort()
      loadRequestId += 1
      loading.value = false
      stats.value = null
      historyRows.value = []
      historyPage.value = 1
      void load(1)
    },
    { immediate: true },
  )

  onBeforeUnmount(() => {
    activeController?.abort()
    loadRequestId += 1
  })

  const $ = ui.bindings({
    t,
    emit,
    platformLabel,
    formatDate,
    formatExpiry,
    formatPoints,
    stats,
    loading,
    error,
    periods,
    formatUSD,
    formatNumber,
    rangeOptions,
    selectedRange,
    customTo,
    customFrom,
    customRangeValid,
    chartRows,
    moneyChartData,
    moneyChartOptions,
    usageChartData,
    usageChartOptions,
    historyRows,
    loadMore,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        'data-s-cfa157364': '',
        show: ctx.props.show,
        title: $.t('admin.accounts.profit.title'),
        width: 'full',
        onClose: () => {
          $.emit('close')
        },
      })}
    >
      {ctx.props.account ? (
        <div data-s-cfa157364="" className="account-profit-modal">
          {
            <div data-s-cfa157364="" className="account-profit-modal__header">
              {
                <div data-s-cfa157364="">
                  {<h4 data-s-cfa157364="">{ui.text(ctx.props.account.name)}</h4>}
                  {
                    <span data-s-cfa157364="">
                      {ui.text(ctx.props.account.id)}
                      {' · '}
                      {ui.text($.platformLabel(ctx.props.account.platform))}
                      {' · '}
                      {ui.text(ctx.props.account.subscription_tier || $.t('admin.accounts.profit.noTier'))}
                    </span>
                  }
                  {
                    <small data-s-cfa157364="">
                      {ui.text($.t('admin.accounts.profit.accountCreated'))}
                      {': '}
                      {ui.text($.formatDate(ctx.props.account.created_at))}
                      {' · '}
                      {ui.text($.t('admin.accounts.profit.accountExpires'))}
                      {': '}
                      {ui.text($.formatExpiry(ctx.props.account.expires_at))}
                    </small>
                  }
                </div>
              }
              {
                <div data-s-cfa157364="" className="account-profit-modal__unit">
                  {<span data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.unitHint'))}</span>}
                  {$.stats && $.stats.subscription_cost_points != null ? (
                    <span data-s-cfa157364="" className="account-profit-modal__subscription-cost">
                      {ui.text($.t('admin.accounts.profit.subscriptionCost'))}
                      {': '}
                      {ui.text($.formatPoints($.stats.subscription_cost_points))}
                    </span>
                  ) : null}
                </div>
              }
            </div>
          }
          {$.loading && !$.stats ? (
            <LoadingState {...ui.props({ 'data-s-cfa157364': '', variant: 'section' })} />
          ) : $.error ? (
            <div data-s-cfa157364="" className="account-profit-modal__error">
              {ui.text($.error)}
            </div>
          ) : $.stats ? (
            <>
              {
                <div data-s-cfa157364="" className="account-profit-modal__periods">
                  {ui.list($.periods, (period) => (
                    <section
                      key={period.key}
                      {...ui.dom({
                        'data-s-cfa157364': '',
                        className: ['account-profit-modal__period', `is-${period.key}`],
                      })}
                    >
                      {
                        <div data-s-cfa157364="" className="account-profit-modal__period-title">
                          {ui.text(period.label)}
                        </div>
                      }
                      {
                        <div data-s-cfa157364="" className="account-profit-modal__metrics">
                          {
                            <div data-s-cfa157364="">
                              {
                                <span data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.revenuePoints'))}
                                </span>
                              }
                              {
                                <strong data-s-cfa157364="" className="is-revenue">
                                  {ui.text($.formatPoints(period.value.revenue_points))}
                                </strong>
                              }
                            </div>
                          }
                          {
                            <div data-s-cfa157364="">
                              {
                                <span data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.upstreamCost'))}
                                </span>
                              }
                              {
                                <strong data-s-cfa157364="" className="is-cost">
                                  {ui.text($.formatUSD(period.value.cost_usd))}
                                </strong>
                              }
                            </div>
                          }
                          {period.value.subscription_cost_points != null ? (
                            <div data-s-cfa157364="">
                              {
                                <span data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.subscriptionCost'))}
                                </span>
                              }
                              {
                                <strong data-s-cfa157364="" className="is-subscription-cost">
                                  {ui.text($.formatPoints(period.value.subscription_cost_points))}
                                </strong>
                              }
                            </div>
                          ) : null}
                          {
                            <div data-s-cfa157364="">
                              {
                                <span data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.profit'))}
                                </span>
                              }
                              {
                                <strong data-s-cfa157364="" className="is-profit">
                                  {ui.text($.formatPoints(period.value.profit_points))}
                                </strong>
                              }
                            </div>
                          }
                          {
                            <div data-s-cfa157364="">
                              {
                                <span data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.tokens'))}
                                </span>
                              }
                              {
                                <strong data-s-cfa157364="" className="is-tokens">
                                  {ui.text($.formatNumber(period.value.tokens))}
                                </strong>
                              }
                            </div>
                          }
                          {
                            <div data-s-cfa157364="">
                              {
                                <span data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.requests'))}
                                </span>
                              }
                              {
                                <strong data-s-cfa157364="">
                                  {ui.text($.formatNumber(period.value.requests))}
                                </strong>
                              }
                            </div>
                          }
                        </div>
                      }
                      {period.key === 'period_30d' && period.value.subscription_cost_points != null ? (
                        <p data-s-cfa157364="" className="account-profit-modal__formula">
                          {ui.text(
                            $.t('admin.accounts.profit.period30dProfitFormula', {
                              cost: $.formatPoints(period.value.subscription_cost_points),
                            }),
                          )}
                        </p>
                      ) : null}
                    </section>
                  ))}
                </div>
              }
              {
                <div data-s-cfa157364="" className="account-profit-modal__history-head">
                  {
                    <div data-s-cfa157364="">
                      {<h4 data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.dailyChart'))}</h4>}
                      {
                        <span data-s-cfa157364="">
                          {ui.text($.t('admin.accounts.profit.dailyChartHint'))}
                        </span>
                      }
                    </div>
                  }
                  {
                    <div data-s-cfa157364="" className="account-profit-modal__range-tabs">
                      {ui.list($.rangeOptions, (option) => (
                        <LiquidButton
                          key={option.value}
                          {...ui.props({
                            'data-s-cfa157364': '',
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'account-profit-modal__range-tab',
                              {
                                'is-active': $.selectedRange === option.value,
                              },
                            ],
                            disabled: $.loading,
                            onClick: () => {
                              $.selectedRange = option.value
                            },
                          })}
                        >
                          {ui.text(option.label)}
                        </LiquidButton>
                      ))}
                    </div>
                  }
                </div>
              }
              {$.selectedRange === 'custom' ? (
                <div data-s-cfa157364="" className="account-profit-modal__custom-range">
                  {
                    <label data-s-cfa157364="">
                      {<span data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.rangeFrom'))}</span>}
                      {
                        <DateTimePicker
                          {...ui.props({
                            'data-s-cfa157364': '',
                            type: 'date',
                            max: $.customTo || undefined,
                            modelValue: $.customFrom,
                            onUpdateModelValue: ($next: any) => {
                              $.customFrom = $next
                            },
                          })}
                        />
                      }
                    </label>
                  }
                  {
                    <label data-s-cfa157364="">
                      {<span data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.rangeTo'))}</span>}
                      {
                        <DateTimePicker
                          {...ui.props({
                            'data-s-cfa157364': '',
                            type: 'date',
                            min: $.customFrom || undefined,
                            modelValue: $.customTo,
                            onUpdateModelValue: ($next: any) => {
                              $.customTo = $next
                            },
                          })}
                        />
                      }
                    </label>
                  }
                  {$.customFrom && $.customTo && !$.customRangeValid ? (
                    <span data-s-cfa157364="" className="account-profit-modal__range-error">
                      {ui.text($.t('admin.accounts.profit.rangeInvalid'))}
                    </span>
                  ) : null}
                </div>
              ) : null}
              {
                <div data-s-cfa157364="" className="account-profit-modal__charts">
                  {
                    <section data-s-cfa157364="" className="account-profit-modal__chart-panel">
                      {<h5 data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.moneyTrend'))}</h5>}
                      {!$.chartRows.length ? (
                        <div data-s-cfa157364="" className="account-profit-modal__chart-empty">
                          {ui.text($.t('admin.accounts.profit.noHistory'))}
                        </div>
                      ) : (
                        <D3LineChart
                          {...ui.props({
                            'data-s-cfa157364': '',
                            data: $.moneyChartData,
                            options: $.moneyChartOptions,
                            'aria-label': $.t('admin.accounts.profit.moneyTrend'),
                          })}
                        />
                      )}
                    </section>
                  }
                  {
                    <section data-s-cfa157364="" className="account-profit-modal__chart-panel">
                      {<h5 data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.usageTrend'))}</h5>}
                      {!$.chartRows.length ? (
                        <div data-s-cfa157364="" className="account-profit-modal__chart-empty">
                          {ui.text($.t('admin.accounts.profit.noHistory'))}
                        </div>
                      ) : (
                        <D3LineChart
                          {...ui.props({
                            'data-s-cfa157364': '',
                            data: $.usageChartData,
                            options: $.usageChartOptions,
                            'aria-label': $.t('admin.accounts.profit.usageTrend'),
                          })}
                        />
                      )}
                    </section>
                  }
                </div>
              }
              {
                <div data-s-cfa157364="" className="account-profit-modal__history-head">
                  {
                    <div data-s-cfa157364="">
                      {<h4 data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.history'))}</h4>}
                      {<span data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.historyHint'))}</span>}
                    </div>
                  }
                  {
                    <span data-s-cfa157364="">
                      {ui.text(
                        $.t('admin.accounts.profit.days', {
                          count: $.stats.total,
                        }),
                      )}
                    </span>
                  }
                </div>
              }
              {!$.historyRows.length ? (
                <div data-s-cfa157364="" className="account-profit-modal__empty">
                  {ui.text($.t('admin.accounts.profit.noHistory'))}
                </div>
              ) : (
                <div data-s-cfa157364="" className="account-profit-modal__table-wrap">
                  {
                    <table data-s-cfa157364="" className="account-profit-modal__table">
                      {
                        <thead data-s-cfa157364="">
                          {
                            <tr data-s-cfa157364="">
                              {<th data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.date'))}</th>}
                              {
                                <th data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.revenuePoints'))}
                                </th>
                              }
                              {
                                <th data-s-cfa157364="">
                                  {ui.text($.t('admin.accounts.profit.upstreamCost'))}
                                </th>
                              }
                              {<th data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.profit'))}</th>}
                              {<th data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.tokens'))}</th>}
                              {<th data-s-cfa157364="">{ui.text($.t('admin.accounts.profit.requests'))}</th>}
                            </tr>
                          }
                        </thead>
                      }
                      {
                        <tbody data-s-cfa157364="">
                          {ui.list($.historyRows, (row) => (
                            <tr key={row.date} data-s-cfa157364="">
                              {<td data-s-cfa157364="">{ui.text(row.date)}</td>}
                              {
                                <td data-s-cfa157364="" className="is-revenue">
                                  {ui.text($.formatPoints(row.revenue_points))}
                                </td>
                              }
                              {
                                <td data-s-cfa157364="" className="is-cost">
                                  {ui.text($.formatUSD(row.cost_usd))}
                                </td>
                              }
                              {
                                <td data-s-cfa157364="" className="is-profit">
                                  {ui.text($.formatPoints(row.profit_points))}
                                </td>
                              }
                              {
                                <td data-s-cfa157364="" className="is-tokens">
                                  {ui.text($.formatNumber(row.tokens))}
                                </td>
                              }
                              {<td data-s-cfa157364="">{ui.text($.formatNumber(row.requests))}</td>}
                            </tr>
                          ))}
                        </tbody>
                      }
                    </table>
                  }
                </div>
              )}
              {$.stats.has_more ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-cfa157364': '',
                    variant: 'ghost',
                    type: 'button',
                    className: 'account-profit-modal__load-more',
                    disabled: $.loading,
                    onClick: $.loadMore,
                  })}
                >
                  {ui.text($.loading ? $.t('common.loading') : $.t('admin.accounts.profit.loadMore'))}
                </LiquidButton>
              ) : null}
            </>
          ) : null}
        </div>
      ) : null}
    </BaseDialog>
  )
})
