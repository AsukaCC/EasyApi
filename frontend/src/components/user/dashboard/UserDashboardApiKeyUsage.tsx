import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import LoadingState from '@/components/common/LoadingState'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import type { D3ChartData, D3ChartOptions, D3LineTooltipItem } from '@/components/charts/d3/chartTypes'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import type { ApiKey, TrendDataPoint } from '@/types'
import { formatPointAmount, formatPoints } from '@/utils/format'
import { RouterLink } from '@/router/navigation'
import './UserDashboardApiKeyUsage.css'
import './UserDashboardApiKeyUsage1.css'

import * as ui from '@/ui/view'

export default ui.view(
  'UserDashboardApiKeyUsage',
  ['trend', 'keyCount', 'loading'],
  ['onSelectKey'],
  ['loading'],
  (ctx) => {
    type UsageMetric = 'requests' | 'tokens' | 'cost'

    const props = ctx.inputs<{
      trend: TrendDataPoint[]
      keyCount: number
      loading: boolean
      apiKeys?: ApiKey[]
      selectedApiKeyId?: string | null
    }>()

    const emit = ctx.events<{
      (event: 'select-key', apiKeyId: string | null): void
    }>()

    const { t } = useI18n()
    const selectedMetric = ref<UsageMetric>('requests')

    const apiKeys = computed(() => props.apiKeys ?? [])
    const selectedApiKeyId = computed(() => props.selectedApiKeyId ?? null)
    const keyFilterOptions = computed(() => [
      { value: null, label: t('dashboard.apiKeyUsage.allKeys') },
      ...apiKeys.value.map((apiKey) => ({
        value: apiKey.id,
        label: apiKey.name?.trim() || `#${apiKey.id}`,
      })),
    ])

    function onKeyFilterChange(value: string | number | boolean | null) {
      emit('select-key', typeof value === 'string' && value ? value : null)
    }

    const normalizedTrend = computed<TrendDataPoint[]>(() => {
      const pointsByDate = new Map(props.trend.map((point) => [point.date.slice(0, 10), point]))
      const today = new Date()
      today.setHours(0, 0, 0, 0)

      return Array.from({ length: 7 }, (_, index) => {
        const date = new Date(today)
        date.setDate(today.getDate() - 6 + index)
        const dateKey = formatLocalDate(date)
        return (
          pointsByDate.get(dateKey) ?? {
            date: dateKey,
            requests: 0,
            input_tokens: 0,
            output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            total_tokens: 0,
            cost: 0,
            actual_cost: 0,
          }
        )
      })
    })

    const totals = computed(() =>
      normalizedTrend.value.reduce(
        (result, point) => ({
          requests: result.requests + point.requests,
          tokens: result.tokens + point.total_tokens,
          cost: result.cost + point.actual_cost,
        }),
        { requests: 0, tokens: 0, cost: 0 },
      ),
    )

    const hasUsage = computed(
      () => totals.value.requests > 0 || totals.value.tokens > 0 || totals.value.cost > 0,
    )

    const metricOptions = computed<Array<{ value: UsageMetric; label: string }>>(() => [
      { value: 'requests', label: t('dashboard.requests') },
      { value: 'tokens', label: t('dashboard.tokens') },
      { value: 'cost', label: t('dashboard.apiKeyUsage.chartCost') },
    ])

    const metricColor = computed(
      () =>
        ({
          requests: '#2563eb',
          tokens: '#059669',
          cost: '#d97706',
        })[selectedMetric.value],
    )

    const metricValues = computed(() =>
      normalizedTrend.value.map((point) => {
        if (selectedMetric.value === 'tokens') return point.total_tokens
        if (selectedMetric.value === 'cost') return point.actual_cost
        return point.requests
      }),
    )

    const metricLabel = computed(
      () => metricOptions.value.find((option) => option.value === selectedMetric.value)?.label ?? '',
    )

    const chartData = computed<D3ChartData>(() => ({
      labels: normalizedTrend.value.map((point) => formatDateLabel(point.date)),
      datasets: [
        {
          label: metricLabel.value,
          data: metricValues.value,
          borderColor: metricColor.value,
          backgroundColor: `${metricColor.value}1f`,
          borderWidth: 2,
          fill: true,
          pointBackgroundColor: metricColor.value,
          pointBorderColor: '#ffffff',
          pointBorderWidth: 2,
          pointRadius: 3,
          pointHoverRadius: 5,
          tension: 0.32,
        },
      ],
    }))

    const chartOptions = computed<D3ChartOptions>(() => {
      const isDark = document.documentElement.classList.contains('dark')
      const textColor = isDark ? '#cbd5e1' : '#71717a'
      const gridColor = isDark ? 'rgba(148, 163, 184, 0.16)' : 'rgba(148, 163, 184, 0.2)'

      return {
        responsive: true,
        maintainAspectRatio: false,
        interaction: { intersect: false, mode: 'index' },
        plugins: {
          legend: { display: false },
          tooltip: {
            displayColors: false,
            callbacks: {
              label: (context: D3LineTooltipItem) =>
                `${metricLabel.value}: ${formatMetric(Number(context.raw))}`,
            },
          },
        },
        scales: {
          x: {
            border: { display: false },
            grid: { display: false },
            ticks: { color: textColor, maxRotation: 0 },
          },
          y: {
            beginAtZero: true,
            border: { display: false },
            grid: { color: gridColor },
            ticks: {
              color: textColor,
              precision: selectedMetric.value === 'cost' ? undefined : 0,
              callback: (value: string | number) => formatAxisValue(Number(value)),
            },
          },
        },
      }
    })

    function formatDateLabel(value: string) {
      const parts = value.slice(0, 10).split('-')
      if (parts.length !== 3) return value
      return `${Number(parts[1])}/${Number(parts[2])}`
    }

    function formatLocalDate(value: Date) {
      return formatDateValue(value, 'YYYY-MM-DD')
    }

    function formatMetric(value: number) {
      if (selectedMetric.value === 'cost') return formatPoints(value)
      if (selectedMetric.value === 'tokens') return formatTokens(value)
      return formatNumber(value)
    }

    function formatAxisValue(value: number) {
      if (selectedMetric.value === 'cost') return formatPointAmount(value)
      return formatCompact(value)
    }

    const formatNumber = (value: number) => value.toLocaleString()
    const formatCompact = (value: number) =>
      Intl.NumberFormat(undefined, {
        notation: 'compact',
        maximumFractionDigits: 1,
      }).format(value)
    const formatTokens = (value: number) => {
      if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`
      if (value >= 1000) return `${(value / 1000).toFixed(1)}K`
      return value.toLocaleString()
    }

    const $ = ui.bindings({
      t,
      formatNumber,
      totals,
      formatTokens,
      formatPoints,
      selectedApiKeyId,
      keyFilterOptions,
      onKeyFilterChange,
      apiKeys,
      hasUsage,
      metricOptions,
      selectedMetric,
      chartData,
      chartOptions,
    })
    return () => (
      <section
        {...ui.dom({
          'data-s-aa68f68b8': '',
          className: 'dashboard-key-usage card',
          'aria-label': $.t('dashboard.apiKeyUsage.title'),
        })}
      >
        {
          <header data-s-aa68f68b8="" className="dashboard-key-usage__header">
            {
              <div data-s-aa68f68b8="">
                {
                  <h2 data-s-aa68f68b8="" className="dashboard-key-usage__title">
                    {ui.text($.t('dashboard.apiKeyUsage.title'))}
                  </h2>
                }
                {
                  <p data-s-aa68f68b8="" className="dashboard-key-usage__description">
                    {ui.text($.t('dashboard.apiKeyUsage.description'))}
                  </p>
                }
              </div>
            }
            {
              <RouterLink
                {...ui.props({ 'data-s-aa68f68b8': '', to: '/keys', className: 'dashboard-key-usage__link' })}
              >
                {ui.text($.t('dashboard.apiKeyUsage.manage'))}{' '}
                {<Icon {...ui.props({ 'data-s-aa68f68b8': '', name: 'arrowRight', size: 'sm' })} />}
              </RouterLink>
            }
          </header>
        }
        {ctx.props.loading ? (
          <LoadingState
            {...ui.props({
              'data-s-aa68f68b8': '',
              variant: 'section',
              size: 'lg',
              className: 'dashboard-key-usage__state',
            })}
          />
        ) : ctx.props.keyCount === 0 ? (
          <div data-s-aa68f68b8="" className="dashboard-key-usage__state dashboard-key-usage__state--empty">
            {<Icon {...ui.props({ 'data-s-aa68f68b8': '', name: 'key', size: 'xl' })} />}
            {
              <div data-s-aa68f68b8="">
                {
                  <p data-s-aa68f68b8="" className="dashboard-key-usage__empty-title">
                    {ui.text($.t('dashboard.apiKeyUsage.emptyTitle'))}
                  </p>
                }
                {
                  <p data-s-aa68f68b8="" className="dashboard-key-usage__description">
                    {ui.text($.t('dashboard.apiKeyUsage.emptyDescription'))}
                  </p>
                }
              </div>
            }
          </div>
        ) : (
          <>
            {
              <div data-s-aa68f68b8="" className="dashboard-key-usage__totals">
                {
                  <div data-s-aa68f68b8="" className="dashboard-key-usage__total">
                    {<span data-s-aa68f68b8="">{ui.text($.t('dashboard.apiKeyUsage.keys'))}</span>}
                    {<strong data-s-aa68f68b8="">{ui.text($.formatNumber(ctx.props.keyCount))}</strong>}
                  </div>
                }
                {
                  <div data-s-aa68f68b8="" className="dashboard-key-usage__total">
                    {<span data-s-aa68f68b8="">{ui.text($.t('dashboard.apiKeyUsage.requests'))}</span>}
                    {<strong data-s-aa68f68b8="">{ui.text($.formatNumber($.totals.requests))}</strong>}
                  </div>
                }
                {
                  <div data-s-aa68f68b8="" className="dashboard-key-usage__total">
                    {<span data-s-aa68f68b8="">{ui.text($.t('dashboard.apiKeyUsage.tokens'))}</span>}
                    {<strong data-s-aa68f68b8="">{ui.text($.formatTokens($.totals.tokens))}</strong>}
                  </div>
                }
                {
                  <div data-s-aa68f68b8="" className="dashboard-key-usage__total">
                    {<span data-s-aa68f68b8="">{ui.text($.t('dashboard.apiKeyUsage.cost'))}</span>}
                    {<strong data-s-aa68f68b8="">{ui.text($.formatPoints($.totals.cost))}</strong>}
                  </div>
                }
              </div>
            }
            {$.apiKeys.length > 0 ? (
              <div data-s-aa68f68b8="" className="dashboard-key-usage__key-filter">
                {
                  <span data-s-aa68f68b8="" className="dashboard-key-usage__key-filter-label">
                    {ui.text($.t('dashboard.apiKeyUsage.keyFilter'))}
                  </span>
                }
                {
                  <Select
                    {...ui.props({
                      'data-s-aa68f68b8': '',
                      modelValue: $.selectedApiKeyId,
                      options: $.keyFilterOptions,
                      placeholder: $.t('dashboard.apiKeyUsage.keyPlaceholder'),
                      searchable: 'auto',
                      className: 'dashboard-key-usage__key-select',
                      'aria-label': $.t('dashboard.apiKeyUsage.keyFilter'),
                      onUpdateModelValue: $.onKeyFilterChange,
                    })}
                  />
                }
              </div>
            ) : null}
            {
              <div data-s-aa68f68b8="" className="dashboard-key-usage__chart-toolbar">
                {!$.hasUsage ? (
                  <p data-s-aa68f68b8="" className="dashboard-key-usage__chart-empty">
                    {ui.text($.t('dashboard.apiKeyUsage.noUsageTitle'))}
                  </p>
                ) : null}
                {
                  <div
                    {...ui.dom({
                      'data-s-aa68f68b8': '',
                      className: 'dashboard-key-usage__segments',
                      role: 'group',
                      'aria-label': $.t('dashboard.apiKeyUsage.metric'),
                    })}
                  >
                    {ui.list($.metricOptions, (option) => (
                      <LiquidButton
                        key={option.value}
                        {...ui.props({
                          'data-s-aa68f68b8': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'dashboard-key-usage__segment',
                            {
                              'dashboard-key-usage__segment--active': $.selectedMetric === option.value,
                            },
                          ],
                          'aria-pressed': $.selectedMetric === option.value,
                          onClick: () => {
                            $.selectedMetric = option.value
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
            {
              <div data-s-aa68f68b8="" className="dashboard-key-usage__chart">
                {
                  <D3LineChart
                    {...ui.props({ 'data-s-aa68f68b8': '', data: $.chartData, options: $.chartOptions })}
                  />
                }
              </div>
            }
          </>
        )}
      </section>
    )
  },
)
