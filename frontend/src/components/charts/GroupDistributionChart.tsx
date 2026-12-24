import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import D3DonutChart from '@/components/charts/d3/D3DonutChart'
import UserBreakdownSubTable from './UserBreakdownSubTable'
import type { GroupStat, UserBreakdownItem } from '@/types'
import { getUserBreakdown } from '@/api/admin/dashboard'
import { formatUsagePoints } from '@/utils/format'
import './GroupDistributionChart.css'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupDistributionChart',
  [
    'groupStats',
    'loading',
    'metric',
    'showMetricToggle',
    'enableBreakdown',
    'startDate',
    'endDate',
    'filters',
  ],
  ['onUpdateMetric'],
  [],
  (ctx) => {
    const { t } = useI18n()

    type DistributionMetric = 'tokens' | 'actual_cost'

    const props = ctx.defaults<{
      groupStats: GroupStat[]
      loading?: boolean
      metric?: DistributionMetric
      showMetricToggle?: boolean
      enableBreakdown?: boolean
      showAccountCost?: boolean
      startDate?: string
      endDate?: string
      filters?: Record<string, any>
    }>({
      loading: false,
      metric: 'tokens',
      showMetricToggle: false,
      enableBreakdown: true,
      showAccountCost: true,
    })

    const emit = ctx.events<{
      'update:metric': [value: DistributionMetric]
    }>()

    const expandedKey = ref<string | null>(null)
    const breakdownItems = ref<UserBreakdownItem[]>([])
    const breakdownLoading = ref(false)
    const showAccountCost = computed(() => props.showAccountCost)
    const distributionColspan = computed(() => (showAccountCost.value ? 6 : 5))

    const toggleBreakdown = async (type: string, id: string | string) => {
      const key = `${type}-${id}`
      if (expandedKey.value === key) {
        expandedKey.value = null
        return
      }
      expandedKey.value = key
      breakdownLoading.value = true
      breakdownItems.value = []
      try {
        const res = await getUserBreakdown({
          ...props.filters,
          start_date: props.startDate,
          end_date: props.endDate,
          group_id: id,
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
    ]

    const displayGroupStats = computed(() => {
      if (!props.groupStats?.length) return []

      const metricKey = props.metric === 'actual_cost' ? 'actual_cost' : 'total_tokens'
      return [...props.groupStats].sort((a, b) => toFiniteNumber(b[metricKey]) - toFiniteNumber(a[metricKey]))
    })

    const chartData = computed(() => {
      if (!props.groupStats?.length) return null

      return {
        labels: displayGroupStats.value.map((g) => g.group_name || String(g.group_id)),
        datasets: [
          {
            data: displayGroupStats.value.map((g) =>
              toFiniteNumber(props.metric === 'actual_cost' ? g.actual_cost : g.total_tokens),
            ),
            backgroundColor: chartColors.slice(0, displayGroupStats.value.length),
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
      return toFiniteNumber(value).toLocaleString()
    }

    const toFiniteNumber = (value: unknown): number => {
      const numberValue = Number(value)
      return Number.isFinite(numberValue) ? numberValue : 0
    }

    const formatCost = (value: number | null | undefined): string => {
      const safeValue = toFiniteNumber(value)
      if (safeValue >= 1000) {
        return (safeValue / 1000).toFixed(2) + 'K'
      } else if (safeValue >= 1) {
        return safeValue.toFixed(2)
      } else if (safeValue >= 0.01) {
        return safeValue.toFixed(3)
      }
      return safeValue.toFixed(4)
    }

    const $ = ui.bindings({
      t,
      emit,
      chartData,
      doughnutOptions,
      showAccountCost,
      displayGroupStats,
      toggleBreakdown,
      expandedKey,
      formatNumber,
      formatTokens,
      formatUsagePoints,
      formatCost,
      distributionColspan,
      breakdownItems,
      breakdownLoading,
    })
    return () => (
      <div data-s-c70f8fa51="" className="components-charts-group-distribution-chart__panel card">
        {
          <div data-s-c70f8fa51="" className="components-charts-group-distribution-chart__panel-2">
            {
              <h3 data-s-c70f8fa51="" className="components-charts-group-distribution-chart__heading">
                {ui.text($.t('admin.dashboard.groupDistribution'))}
              </h3>
            }
            {ctx.props.showMetricToggle ? (
              <div data-s-c70f8fa51="" className="components-charts-group-distribution-chart__panel-3">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-c70f8fa51': '',
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-charts-group-distribution-chart__action',
                        ctx.props.metric === 'tokens'
                          ? 'components-charts-group-distribution-chart__action-2'
                          : 'components-charts-group-distribution-chart__action-3',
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
                      'data-s-c70f8fa51': '',
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-charts-group-distribution-chart__action',
                        ctx.props.metric === 'actual_cost'
                          ? 'components-charts-group-distribution-chart__action-2'
                          : 'components-charts-group-distribution-chart__action-3',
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
        {ctx.props.loading ? (
          <LoadingState
            {...ui.props({
              'data-s-c70f8fa51': '',
              variant: 'section',
              className: 'components-charts-group-distribution-chart__panel-4',
            })}
          />
        ) : $.displayGroupStats.length > 0 && $.chartData ? (
          <div data-s-c70f8fa51="" className="components-charts-group-distribution-chart__panel-5">
            {
              <div data-s-c70f8fa51="" className="components-charts-group-distribution-chart__panel-6">
                {
                  <D3DonutChart
                    {...ui.props({ 'data-s-c70f8fa51': '', data: $.chartData, options: $.doughnutOptions })}
                  />
                }
              </div>
            }
            {
              <div data-s-c70f8fa51="" className="components-charts-group-distribution-chart__panel-7">
                {
                  <table data-s-c70f8fa51="" className="components-charts-group-distribution-chart__table">
                    {
                      <thead data-s-c70f8fa51="">
                        {
                          <tr data-s-c70f8fa51="" className="components-charts-group-distribution-chart__row">
                            {
                              <th
                                data-s-c70f8fa51=""
                                className="components-charts-group-distribution-chart__heading-2"
                              >
                                {ui.text($.t('admin.dashboard.group'))}
                              </th>
                            }
                            {
                              <th
                                data-s-c70f8fa51=""
                                className="components-charts-group-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.requests'))}
                              </th>
                            }
                            {
                              <th
                                data-s-c70f8fa51=""
                                className="components-charts-group-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.tokens'))}
                              </th>
                            }
                            {
                              <th
                                data-s-c70f8fa51=""
                                className="components-charts-group-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.actual'))}
                              </th>
                            }
                            {$.showAccountCost ? (
                              <th
                                data-s-c70f8fa51=""
                                className="components-charts-group-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.accountCost'))}
                              </th>
                            ) : null}
                            {
                              <th
                                data-s-c70f8fa51=""
                                className="components-charts-group-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.standard'))}
                              </th>
                            }
                          </tr>
                        }
                      </thead>
                    }
                    {
                      <tbody data-s-c70f8fa51="">
                        {ui.list($.displayGroupStats, (group) => (
                          <ui.Fragment key={group.group_id}>
                            {
                              <>
                                {
                                  <tr
                                    {...ui.dom({
                                      'data-s-c70f8fa51': '',
                                      className: [
                                        'components-charts-group-distribution-chart__row-2',
                                        ctx.props.enableBreakdown && group.group_id
                                          ? 'components-charts-group-distribution-chart__row-3'
                                          : '',
                                      ],
                                      onClick: () => {
                                        ctx.props.enableBreakdown &&
                                          group.group_id &&
                                          $.toggleBreakdown('group', group.group_id)
                                      },
                                    })}
                                  >
                                    {
                                      <td
                                        {...ui.dom({
                                          'data-s-c70f8fa51': '',
                                          className: [
                                            'components-charts-group-distribution-chart__cell',
                                            ctx.props.enableBreakdown && group.group_id
                                              ? 'components-charts-group-distribution-chart__cell-7'
                                              : 'components-charts-group-distribution-chart__cell-8',
                                          ],
                                          title: group.group_name || String(group.group_id),
                                        })}
                                      >
                                        {
                                          <span
                                            data-s-c70f8fa51=""
                                            className="components-charts-group-distribution-chart__text"
                                          >
                                            {ctx.props.enableBreakdown &&
                                            group.group_id &&
                                            $.expandedKey === `group-${group.group_id}` ? (
                                              <svg
                                                data-s-c70f8fa51=""
                                                className="components-charts-group-distribution-chart__icon"
                                                fill="none"
                                                stroke="currentColor"
                                                viewBox="0 0 24 24"
                                              >
                                                {
                                                  <path
                                                    {...ui.dom({
                                                      'data-s-c70f8fa51': '',
                                                      strokeLinecap: 'round',
                                                      strokeLinejoin: 'round',
                                                      strokeWidth: '2',
                                                      d: 'M19 9l-7 7-7-7',
                                                    })}
                                                  />
                                                }
                                              </svg>
                                            ) : ctx.props.enableBreakdown && group.group_id ? (
                                              <svg
                                                data-s-c70f8fa51=""
                                                className="components-charts-group-distribution-chart__icon"
                                                fill="none"
                                                stroke="currentColor"
                                                viewBox="0 0 24 24"
                                              >
                                                {
                                                  <path
                                                    {...ui.dom({
                                                      'data-s-c70f8fa51': '',
                                                      strokeLinecap: 'round',
                                                      strokeLinejoin: 'round',
                                                      strokeWidth: '2',
                                                      d: 'M9 5l7 7-7 7',
                                                    })}
                                                  />
                                                }
                                              </svg>
                                            ) : null}{' '}
                                            {ui.text(group.group_name || $.t('admin.dashboard.noGroup'))}
                                          </span>
                                        }
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-c70f8fa51=""
                                        className="components-charts-group-distribution-chart__cell-2"
                                      >
                                        {ui.text($.formatNumber(group.requests))}
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-c70f8fa51=""
                                        className="components-charts-group-distribution-chart__cell-2"
                                      >
                                        {ui.text($.formatTokens(group.total_tokens))}
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-c70f8fa51=""
                                        className="components-charts-group-distribution-chart__cell-3"
                                      >
                                        {ui.text($.formatUsagePoints(group.actual_cost))}
                                      </td>
                                    }
                                    {$.showAccountCost ? (
                                      <td
                                        data-s-c70f8fa51=""
                                        className="components-charts-group-distribution-chart__cell-4"
                                      >
                                        {' $'}
                                        {ui.text($.formatCost(group.account_cost))}
                                      </td>
                                    ) : null}
                                    {
                                      <td
                                        data-s-c70f8fa51=""
                                        className="components-charts-group-distribution-chart__cell-5"
                                      >
                                        {' $'}
                                        {ui.text($.formatCost(group.cost))}
                                      </td>
                                    }
                                  </tr>
                                }
                                {$.expandedKey === `group-${group.group_id}` ? (
                                  <tr data-s-c70f8fa51="">
                                    {
                                      <td
                                        {...ui.dom({
                                          'data-s-c70f8fa51': '',
                                          colSpan: $.distributionColspan,
                                          className: 'components-charts-group-distribution-chart__cell-6',
                                        })}
                                      >
                                        {
                                          <UserBreakdownSubTable
                                            {...ui.props({
                                              'data-s-c70f8fa51': '',
                                              items: $.breakdownItems,
                                              loading: $.breakdownLoading,
                                              showAccountCost: $.showAccountCost,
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
          <div data-s-c70f8fa51="" className="components-charts-group-distribution-chart__panel-8">
            {ui.text($.t('admin.dashboard.noDataAvailable'))}
          </div>
        )}
      </div>
    )
  },
)
