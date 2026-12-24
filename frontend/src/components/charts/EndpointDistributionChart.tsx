import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import D3DonutChart from '@/components/charts/d3/D3DonutChart'
import UserBreakdownSubTable from './UserBreakdownSubTable'
import type { EndpointStat, UserBreakdownItem } from '@/types'
import { getUserBreakdown } from '@/api/admin/dashboard'
import { formatUsagePoints } from '@/utils/format'
import './EndpointDistributionChart.css'

import * as ui from '@/ui/view'

export default ui.view(
  'EndpointDistributionChart',
  [
    'endpointStats',
    'upstreamEndpointStats',
    'endpointPathStats',
    'loading',
    'title',
    'metric',
    'source',
    'showMetricToggle',
    'showSourceToggle',
    'enableBreakdown',
    'startDate',
    'endDate',
    'filters',
  ],
  ['onUpdateMetric', 'onUpdateSource'],
  [],
  (ctx) => {
    const { t } = useI18n()

    type DistributionMetric = 'tokens' | 'actual_cost'
    type EndpointSource = 'inbound' | 'upstream' | 'path'

    const props = ctx.defaults<{
      endpointStats: EndpointStat[]
      upstreamEndpointStats?: EndpointStat[]
      endpointPathStats?: EndpointStat[]
      loading?: boolean
      title?: string
      metric?: DistributionMetric
      source?: EndpointSource
      showMetricToggle?: boolean
      showSourceToggle?: boolean
      enableBreakdown?: boolean
      startDate?: string
      endDate?: string
      filters?: Record<string, any>
    }>({
      upstreamEndpointStats: () => [],
      endpointPathStats: () => [],
      loading: false,
      title: '',
      metric: 'tokens',
      source: 'inbound',
      showMetricToggle: false,
      showSourceToggle: false,
      enableBreakdown: true,
    })

    const emit = ctx.events<{
      'update:metric': [value: DistributionMetric]
      'update:source': [value: EndpointSource]
    }>()

    const expandedKey = ref<string | null>(null)
    const breakdownItems = ref<UserBreakdownItem[]>([])
    const breakdownLoading = ref(false)

    const toggleBreakdown = async (endpoint: string) => {
      if (expandedKey.value === endpoint) {
        expandedKey.value = null
        return
      }
      expandedKey.value = endpoint
      breakdownLoading.value = true
      breakdownItems.value = []
      try {
        const res = await getUserBreakdown({
          ...props.filters,
          start_date: props.startDate,
          end_date: props.endDate,
          endpoint,
          endpoint_type: props.source,
        })
        breakdownItems.value = res.users || []
      } catch {
        breakdownItems.value = []
      } finally {
        breakdownLoading.value = false
      }
    }

    const chartColors = [
      '#3b82f6',
      '#10b981',
      '#f59e0b',
      '#ef4444',
      '#8b5cf6',
      '#ec4899',
      '#14b8a6',
      '#f97316',
      '#6366f1',
      '#84cc16',
      '#06b6d4',
      '#a855f7',
    ]

    const displayEndpointStats = computed(() => {
      const sourceStats =
        props.source === 'upstream'
          ? props.upstreamEndpointStats
          : props.source === 'path'
            ? props.endpointPathStats
            : props.endpointStats
      if (!sourceStats?.length) return []

      const metricKey = props.metric === 'actual_cost' ? 'actual_cost' : 'total_tokens'
      return [...sourceStats].sort((a, b) => b[metricKey] - a[metricKey])
    })

    const chartData = computed(() => {
      if (!displayEndpointStats.value?.length) return null

      return {
        labels: displayEndpointStats.value.map((item) => item.endpoint),
        datasets: [
          {
            data: displayEndpointStats.value.map((item) =>
              props.metric === 'actual_cost' ? item.actual_cost : item.total_tokens,
            ),
            backgroundColor: chartColors.slice(0, displayEndpointStats.value.length),
            borderWidth: 0,
          },
        ],
      }
    })

    const doughnutOptions = computed(() => ({
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: {
          display: false,
        },
        tooltip: {
          callbacks: {
            label: (context: any) => {
              const value = context.raw as number
              const total = context.dataset.data.reduce((a: number, b: number) => a + b, 0)
              const percentage = total > 0 ? ((value / total) * 100).toFixed(1) : '0.0'
              const formattedValue =
                props.metric === 'actual_cost' ? formatUsagePoints(value) : formatTokens(value)
              return `${context.label}: ${formattedValue} (${percentage}%)`
            },
          },
        },
      },
    }))

    const formatTokens = (value: number): string => {
      if (value >= 1_000_000_000) {
        return `${(value / 1_000_000_000).toFixed(2)}B`
      } else if (value >= 1_000_000) {
        return `${(value / 1_000_000).toFixed(2)}M`
      } else if (value >= 1_000) {
        return `${(value / 1_000).toFixed(2)}K`
      }
      return value.toLocaleString()
    }

    const formatNumber = (value: number): string => {
      return value.toLocaleString()
    }

    const formatCost = (value: number): string => {
      if (value >= 1000) {
        return (value / 1000).toFixed(2) + 'K'
      } else if (value >= 1) {
        return value.toFixed(2)
      } else if (value >= 0.01) {
        return value.toFixed(3)
      }
      return value.toFixed(4)
    }

    const $ = ui.bindings({
      t,
      emit,
      chartData,
      doughnutOptions,
      displayEndpointStats,
      toggleBreakdown,
      expandedKey,
      formatNumber,
      formatTokens,
      formatUsagePoints,
      formatCost,
      breakdownItems,
      breakdownLoading,
    })
    return () => (
      <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel card">
        {
          <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-2">
            {
              <h3 data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__heading">
                {ui.text(ctx.props.title || $.t('usage.endpointDistribution'))}
              </h3>
            }
            {
              <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-3">
                {ctx.props.showSourceToggle ? (
                  <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-4">
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-755d39bb7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-endpoint-distribution-chart__action',
                            ctx.props.source === 'inbound'
                              ? 'components-charts-endpoint-distribution-chart__action-2'
                              : 'components-charts-endpoint-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:source', 'inbound')
                          },
                        })}
                      >
                        {ui.text($.t('usage.inbound'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-755d39bb7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-endpoint-distribution-chart__action',
                            ctx.props.source === 'upstream'
                              ? 'components-charts-endpoint-distribution-chart__action-2'
                              : 'components-charts-endpoint-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:source', 'upstream')
                          },
                        })}
                      >
                        {ui.text($.t('usage.upstream'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-755d39bb7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-endpoint-distribution-chart__action',
                            ctx.props.source === 'path'
                              ? 'components-charts-endpoint-distribution-chart__action-2'
                              : 'components-charts-endpoint-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:source', 'path')
                          },
                        })}
                      >
                        {ui.text($.t('usage.path'))}
                      </LiquidButton>
                    }
                  </div>
                ) : null}
                {ctx.props.showMetricToggle ? (
                  <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-4">
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-755d39bb7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-endpoint-distribution-chart__action',
                            ctx.props.metric === 'tokens'
                              ? 'components-charts-endpoint-distribution-chart__action-2'
                              : 'components-charts-endpoint-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:metric', 'tokens')
                          },
                        })}
                      >
                        {ui.text($.t('admin.dashboard.metricTokens'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-755d39bb7': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-endpoint-distribution-chart__action',
                            ctx.props.metric === 'actual_cost'
                              ? 'components-charts-endpoint-distribution-chart__action-2'
                              : 'components-charts-endpoint-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:metric', 'actual_cost')
                          },
                        })}
                      >
                        {ui.text($.t('admin.dashboard.metricActualCost'))}
                      </LiquidButton>
                    }
                  </div>
                ) : null}
              </div>
            }
          </div>
        }
        {ctx.props.loading ? (
          <LoadingState
            {...ui.props({
              'data-s-755d39bb7': '',
              variant: 'section',
              className: 'components-charts-endpoint-distribution-chart__panel-5',
            })}
          />
        ) : $.displayEndpointStats.length > 0 && $.chartData ? (
          <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-6">
            {
              <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-7">
                {
                  <D3DonutChart
                    {...ui.props({ 'data-s-755d39bb7': '', data: $.chartData, options: $.doughnutOptions })}
                  />
                }
              </div>
            }
            {
              <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-8">
                {
                  <table data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__table">
                    {
                      <thead data-s-755d39bb7="">
                        {
                          <tr
                            data-s-755d39bb7=""
                            className="components-charts-endpoint-distribution-chart__row"
                          >
                            {
                              <th
                                data-s-755d39bb7=""
                                className="components-charts-endpoint-distribution-chart__heading-2"
                              >
                                {ui.text($.t('usage.endpoint'))}
                              </th>
                            }
                            {
                              <th
                                data-s-755d39bb7=""
                                className="components-charts-endpoint-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.requests'))}
                              </th>
                            }
                            {
                              <th
                                data-s-755d39bb7=""
                                className="components-charts-endpoint-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.tokens'))}
                              </th>
                            }
                            {
                              <th
                                data-s-755d39bb7=""
                                className="components-charts-endpoint-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.actual'))}
                              </th>
                            }
                            {
                              <th
                                data-s-755d39bb7=""
                                className="components-charts-endpoint-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.standard'))}
                              </th>
                            }
                          </tr>
                        }
                      </thead>
                    }
                    {
                      <tbody data-s-755d39bb7="">
                        {ui.list($.displayEndpointStats, (item) => (
                          <ui.Fragment key={item.endpoint}>
                            {
                              <>
                                {
                                  <tr
                                    {...ui.dom({
                                      'data-s-755d39bb7': '',
                                      className: [
                                        'components-charts-endpoint-distribution-chart__row-2',
                                        ctx.props.enableBreakdown
                                          ? 'components-charts-endpoint-distribution-chart__row-3'
                                          : '',
                                      ],
                                      onClick: () => {
                                        ctx.props.enableBreakdown && $.toggleBreakdown(item.endpoint)
                                      },
                                    })}
                                  >
                                    {
                                      <td
                                        {...ui.dom({
                                          'data-s-755d39bb7': '',
                                          className: [
                                            'components-charts-endpoint-distribution-chart__cell',
                                            ctx.props.enableBreakdown
                                              ? 'components-charts-endpoint-distribution-chart__cell-6'
                                              : 'components-charts-endpoint-distribution-chart__cell-7',
                                          ],
                                          title: item.endpoint,
                                        })}
                                      >
                                        {
                                          <span
                                            data-s-755d39bb7=""
                                            className="components-charts-endpoint-distribution-chart__text"
                                          >
                                            {ctx.props.enableBreakdown && $.expandedKey === item.endpoint ? (
                                              <svg
                                                data-s-755d39bb7=""
                                                className="components-charts-endpoint-distribution-chart__icon"
                                                fill="none"
                                                stroke="currentColor"
                                                viewBox="0 0 24 24"
                                              >
                                                {
                                                  <path
                                                    {...ui.dom({
                                                      'data-s-755d39bb7': '',
                                                      strokeLinecap: 'round',
                                                      strokeLinejoin: 'round',
                                                      strokeWidth: '2',
                                                      d: 'M19 9l-7 7-7-7',
                                                    })}
                                                  />
                                                }
                                              </svg>
                                            ) : ctx.props.enableBreakdown ? (
                                              <svg
                                                data-s-755d39bb7=""
                                                className="components-charts-endpoint-distribution-chart__icon"
                                                fill="none"
                                                stroke="currentColor"
                                                viewBox="0 0 24 24"
                                              >
                                                {
                                                  <path
                                                    {...ui.dom({
                                                      'data-s-755d39bb7': '',
                                                      strokeLinecap: 'round',
                                                      strokeLinejoin: 'round',
                                                      strokeWidth: '2',
                                                      d: 'M9 5l7 7-7 7',
                                                    })}
                                                  />
                                                }
                                              </svg>
                                            ) : null}{' '}
                                            {ui.text(item.endpoint)}
                                          </span>
                                        }
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-755d39bb7=""
                                        className="components-charts-endpoint-distribution-chart__cell-2"
                                      >
                                        {ui.text($.formatNumber(item.requests))}
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-755d39bb7=""
                                        className="components-charts-endpoint-distribution-chart__cell-2"
                                      >
                                        {ui.text($.formatTokens(item.total_tokens))}
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-755d39bb7=""
                                        className="components-charts-endpoint-distribution-chart__cell-3"
                                      >
                                        {ui.text($.formatUsagePoints(item.actual_cost))}
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-755d39bb7=""
                                        className="components-charts-endpoint-distribution-chart__cell-4"
                                      >
                                        {' $'}
                                        {ui.text($.formatCost(item.cost))}
                                      </td>
                                    }
                                  </tr>
                                }
                                {$.expandedKey === item.endpoint ? (
                                  <tr data-s-755d39bb7="">
                                    {
                                      <td
                                        {...ui.dom({
                                          'data-s-755d39bb7': '',
                                          colSpan: '5',
                                          className: 'components-charts-endpoint-distribution-chart__cell-5',
                                        })}
                                      >
                                        {
                                          <UserBreakdownSubTable
                                            {...ui.props({
                                              'data-s-755d39bb7': '',
                                              items: $.breakdownItems,
                                              loading: $.breakdownLoading,
                                            })}
                                          />
                                        }
                                      </td>
                                    }
                                  </tr>
                                ) : null}
                              </>
                            }
                          </ui.Fragment>
                        ))}
                      </tbody>
                    }
                  </table>
                }
              </div>
            }
          </div>
        ) : (
          <div data-s-755d39bb7="" className="components-charts-endpoint-distribution-chart__panel-9">
            {ui.text($.t('admin.dashboard.noDataAvailable'))}
          </div>
        )}
      </div>
    )
  },
)
