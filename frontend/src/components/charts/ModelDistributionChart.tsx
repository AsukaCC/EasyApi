import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import D3DonutChart from '@/components/charts/d3/D3DonutChart'
import UserBreakdownSubTable from './UserBreakdownSubTable'
import type { ModelStat, UserSpendingRankingItem, UserBreakdownItem } from '@/types'
import { getUserBreakdown } from '@/api/admin/dashboard'
import { formatPoints } from '@/utils/format'
import './ModelDistributionChart.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ModelDistributionChart',
  [
    'modelStats',
    'upstreamModelStats',
    'mappingModelStats',
    'source',
    'rankingItems',
    'rankingTotalActualCost',
    'rankingTotalRequests',
    'rankingTotalTokens',
    'loading',
    'metric',
    'showSourceToggle',
    'showMetricToggle',
    'enableBreakdown',
    'rankingLoading',
    'rankingError',
    'startDate',
    'endDate',
    'filters',
  ],
  ['onUpdateMetric', 'onUpdateSource', 'onRankingClick'],
  [],
  (ctx) => {
    const { t } = useI18n()

    type DistributionMetric = 'tokens' | 'actual_cost'
    type ModelSource = 'requested' | 'upstream' | 'mapping'
    type RankingDisplayItem = UserSpendingRankingItem & { isOther?: boolean }
    const props = ctx.defaults<{
      modelStats: ModelStat[]
      upstreamModelStats?: ModelStat[]
      mappingModelStats?: ModelStat[]
      source?: ModelSource
      enableRankingView?: boolean
      rankingItems?: UserSpendingRankingItem[]
      rankingTotalActualCost?: number
      rankingTotalRequests?: number
      rankingTotalTokens?: number
      loading?: boolean
      metric?: DistributionMetric
      showSourceToggle?: boolean
      showMetricToggle?: boolean
      enableBreakdown?: boolean
      showAccountCost?: boolean
      rankingLoading?: boolean
      rankingError?: boolean
      startDate?: string
      endDate?: string
      filters?: Record<string, any>
    }>({
      upstreamModelStats: () => [],
      mappingModelStats: () => [],
      source: 'requested',
      enableRankingView: false,
      rankingItems: () => [],
      rankingTotalActualCost: 0,
      rankingTotalRequests: 0,
      rankingTotalTokens: 0,
      loading: false,
      metric: 'tokens',
      showSourceToggle: false,
      showMetricToggle: false,
      enableBreakdown: true,
      showAccountCost: true,
      rankingLoading: false,
      rankingError: false,
    })

    const expandedKey = ref<string | null>(null)
    const breakdownItems = ref<UserBreakdownItem[]>([])
    const breakdownLoading = ref(false)

    const toggleBreakdown = async (type: string, id: string) => {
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
          model: id,
          model_source: props.source,
        })
        breakdownItems.value = res.users || []
      } catch {
        breakdownItems.value = []
      } finally {
        breakdownLoading.value = false
      }
    }

    const emit = ctx.events<{
      'update:metric': [value: DistributionMetric]
      'update:source': [value: ModelSource]
      'ranking-click': [item: UserSpendingRankingItem]
    }>()

    const enableRankingView = computed(() => props.enableRankingView)
    const showAccountCost = computed(() => props.showAccountCost)
    const distributionColspan = computed(() => (showAccountCost.value ? 6 : 5))
    const activeView = ref<'model_distribution' | 'spending_ranking'>('model_distribution')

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

    const displayModelStats = computed(() => {
      const sourceStats =
        props.source === 'upstream'
          ? props.upstreamModelStats
          : props.source === 'mapping'
            ? props.mappingModelStats
            : props.modelStats
      if (!sourceStats?.length) return []

      const metricKey = props.metric === 'actual_cost' ? 'actual_cost' : 'total_tokens'
      return [...sourceStats].sort((a, b) => toFiniteNumber(b[metricKey]) - toFiniteNumber(a[metricKey]))
    })

    const chartData = computed(() => {
      if (!displayModelStats.value.length) return null

      return {
        labels: displayModelStats.value.map((m) => m.model),
        datasets: [
          {
            data: displayModelStats.value.map((m) =>
              toFiniteNumber(props.metric === 'actual_cost' ? m.actual_cost : m.total_tokens),
            ),
            backgroundColor: chartColors.slice(0, displayModelStats.value.length),
            borderWidth: 0,
          },
        ],
      }
    })

    const rankingChartData = computed(() => {
      if (!props.rankingItems?.length) return null

      const labels = props.rankingItems.map((item, index) => `#${index + 1} ${getRankingUserLabel(item)}`)
      const data = props.rankingItems.map((item) => toFiniteNumber(item.actual_cost))
      const backgroundColor = chartColors.slice(0, props.rankingItems.length)

      if (otherRankingItem.value) {
        labels.push(t('admin.dashboard.spendingRankingOther'))
        data.push(otherRankingItem.value.actual_cost)
        backgroundColor.push('#94a3b8')
      }

      return {
        labels,
        datasets: [
          {
            data,
            backgroundColor,
            borderWidth: 0,
          },
        ],
      }
    })

    const otherRankingItem = computed<RankingDisplayItem | null>(() => {
      if (!props.rankingItems?.length) return null

      const rankedActualCost = props.rankingItems.reduce(
        (sum, item) => sum + toFiniteNumber(item.actual_cost),
        0,
      )
      const rankedRequests = props.rankingItems.reduce((sum, item) => sum + toFiniteNumber(item.requests), 0)
      const rankedTokens = props.rankingItems.reduce((sum, item) => sum + toFiniteNumber(item.tokens), 0)

      const otherActualCost = Math.max((props.rankingTotalActualCost || 0) - rankedActualCost, 0)
      const otherRequests = Math.max((props.rankingTotalRequests || 0) - rankedRequests, 0)
      const otherTokens = Math.max((props.rankingTotalTokens || 0) - rankedTokens, 0)

      if (otherActualCost <= 0.000001 && otherRequests <= 0 && otherTokens <= 0) return null

      return {
        user_id: '',
        email: '',
        username: '',
        actual_cost: otherActualCost,
        requests: otherRequests,
        tokens: otherTokens,
        isOther: true,
      }
    })

    const rankingDisplayItems = computed<RankingDisplayItem[]>(() => {
      if (!props.rankingItems?.length) return []
      return otherRankingItem.value
        ? [...props.rankingItems, otherRankingItem.value]
        : [...props.rankingItems]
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
                props.metric === 'actual_cost' ? formatPoints(value) : formatTokens(value)
              return `${context.label}: ${formattedValue} (${percentage}%)`
            },
          },
        },
      },
    }))

    const rankingDoughnutOptions = computed(() => ({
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
              return `${context.label}: ${formatPoints(value)} (${percentage}%)`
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

    const getRankingUserLabel = (item: UserSpendingRankingItem): string => {
      if (item.username?.trim()) return item.username.trim()
      if (item.email?.trim()) return item.email.trim()
      return t('admin.redeem.userPrefix', { id: item.user_id })
    }

    const getRankingRowLabel = (item: RankingDisplayItem): string => {
      if (item.isOther) return t('admin.dashboard.spendingRankingOther')
      return getRankingUserLabel(item)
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
      enableRankingView,
      activeView,
      t,
      emit,
      chartData,
      doughnutOptions,
      showAccountCost,
      displayModelStats,
      toggleBreakdown,
      expandedKey,
      formatNumber,
      formatTokens,
      formatPoints,
      formatCost,
      distributionColspan,
      breakdownItems,
      breakdownLoading,
      rankingChartData,
      rankingDoughnutOptions,
      rankingDisplayItems,
      getRankingRowLabel,
    })
    return () => (
      <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel card">
        {
          <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-2">
            {
              <h3 data-s-3f54e5f47="" className="components-charts-model-distribution-chart__heading">
                {ui.text(
                  !$.enableRankingView || $.activeView === 'model_distribution'
                    ? $.t('admin.dashboard.modelDistribution')
                    : $.t('admin.dashboard.spendingRankingTitle'),
                )}
              </h3>
            }
            {
              <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-3">
                {ctx.props.showSourceToggle ? (
                  <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-4">
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-3f54e5f47': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-model-distribution-chart__action',
                            ctx.props.source === 'requested'
                              ? 'components-charts-model-distribution-chart__action-2'
                              : 'components-charts-model-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:source', 'requested')
                          },
                        })}
                      >
                        {ui.text($.t('usage.requestedModel'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-3f54e5f47': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-model-distribution-chart__action',
                            ctx.props.source === 'upstream'
                              ? 'components-charts-model-distribution-chart__action-2'
                              : 'components-charts-model-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:source', 'upstream')
                          },
                        })}
                      >
                        {ui.text($.t('usage.upstreamModel'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-3f54e5f47': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-model-distribution-chart__action',
                            ctx.props.source === 'mapping'
                              ? 'components-charts-model-distribution-chart__action-2'
                              : 'components-charts-model-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.emit('update:source', 'mapping')
                          },
                        })}
                      >
                        {ui.text($.t('usage.mapping'))}
                      </LiquidButton>
                    }
                  </div>
                ) : null}
                {ctx.props.showMetricToggle ? (
                  <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-4">
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-3f54e5f47': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-model-distribution-chart__action',
                            ctx.props.metric === 'tokens'
                              ? 'components-charts-model-distribution-chart__action-2'
                              : 'components-charts-model-distribution-chart__action-3',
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
                          'data-s-3f54e5f47': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-model-distribution-chart__action',
                            ctx.props.metric === 'actual_cost'
                              ? 'components-charts-model-distribution-chart__action-2'
                              : 'components-charts-model-distribution-chart__action-3',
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
                {$.enableRankingView ? (
                  <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-5">
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-3f54e5f47': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-model-distribution-chart__action',
                            $.activeView === 'model_distribution'
                              ? 'components-charts-model-distribution-chart__action-2'
                              : 'components-charts-model-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.activeView = 'model_distribution'
                          },
                        })}
                      >
                        {ui.text($.t('admin.dashboard.viewModelDistribution'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-3f54e5f47': '',
                          variant: 'ghost',
                          type: 'button',
                          className: [
                            'components-charts-model-distribution-chart__action',
                            $.activeView === 'spending_ranking'
                              ? 'components-charts-model-distribution-chart__action-2'
                              : 'components-charts-model-distribution-chart__action-3',
                          ],
                          onClick: () => {
                            $.activeView = 'spending_ranking'
                          },
                        })}
                      >
                        {ui.text($.t('admin.dashboard.viewSpendingRanking'))}
                      </LiquidButton>
                    }
                  </div>
                ) : null}
              </div>
            }
          </div>
        }
        {$.activeView === 'model_distribution' && ctx.props.loading ? (
          <LoadingState
            {...ui.props({
              'data-s-3f54e5f47': '',
              variant: 'section',
              className: 'components-charts-model-distribution-chart__panel-6',
            })}
          />
        ) : $.activeView === 'model_distribution' && $.displayModelStats.length > 0 && $.chartData ? (
          <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-7">
            {
              <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-8">
                {
                  <D3DonutChart
                    {...ui.props({ 'data-s-3f54e5f47': '', data: $.chartData, options: $.doughnutOptions })}
                  />
                }
              </div>
            }
            {
              <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-9">
                {
                  <table data-s-3f54e5f47="" className="components-charts-model-distribution-chart__table">
                    {
                      <thead data-s-3f54e5f47="">
                        {
                          <tr data-s-3f54e5f47="" className="components-charts-model-distribution-chart__row">
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-2"
                              >
                                {ui.text($.t('admin.dashboard.model'))}
                              </th>
                            }
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.requests'))}
                              </th>
                            }
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.tokens'))}
                              </th>
                            }
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.actual'))}
                              </th>
                            }
                            {$.showAccountCost ? (
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.accountCost'))}
                              </th>
                            ) : null}
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.standard'))}
                              </th>
                            }
                          </tr>
                        }
                      </thead>
                    }
                    {
                      <tbody data-s-3f54e5f47="">
                        {ui.list($.displayModelStats, (model) => (
                          <ui.Fragment key={model.model}>
                            {
                              <>
                                {
                                  <tr
                                    {...ui.dom({
                                      'data-s-3f54e5f47': '',
                                      className: [
                                        'components-charts-model-distribution-chart__row-2',
                                        ctx.props.enableBreakdown
                                          ? 'components-charts-model-distribution-chart__row-3'
                                          : '',
                                      ],
                                      onClick: () => {
                                        ctx.props.enableBreakdown && $.toggleBreakdown('model', model.model)
                                      },
                                    })}
                                  >
                                    {
                                      <td
                                        {...ui.dom({
                                          'data-s-3f54e5f47': '',
                                          className: [
                                            'components-charts-model-distribution-chart__cell',
                                            ctx.props.enableBreakdown
                                              ? 'components-charts-model-distribution-chart__cell-8'
                                              : 'components-charts-model-distribution-chart__cell-9',
                                          ],
                                          title: model.model,
                                        })}
                                      >
                                        {
                                          <span
                                            data-s-3f54e5f47=""
                                            className="components-charts-model-distribution-chart__text"
                                          >
                                            {ctx.props.enableBreakdown &&
                                            $.expandedKey === `model-${model.model}` ? (
                                              <svg
                                                data-s-3f54e5f47=""
                                                className="components-charts-model-distribution-chart__icon"
                                                fill="none"
                                                stroke="currentColor"
                                                viewBox="0 0 24 24"
                                              >
                                                {
                                                  <path
                                                    {...ui.dom({
                                                      'data-s-3f54e5f47': '',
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
                                                data-s-3f54e5f47=""
                                                className="components-charts-model-distribution-chart__icon"
                                                fill="none"
                                                stroke="currentColor"
                                                viewBox="0 0 24 24"
                                              >
                                                {
                                                  <path
                                                    {...ui.dom({
                                                      'data-s-3f54e5f47': '',
                                                      strokeLinecap: 'round',
                                                      strokeLinejoin: 'round',
                                                      strokeWidth: '2',
                                                      d: 'M9 5l7 7-7 7',
                                                    })}
                                                  />
                                                }
                                              </svg>
                                            ) : null}{' '}
                                            {ui.text(model.model)}
                                          </span>
                                        }
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-3f54e5f47=""
                                        className="components-charts-model-distribution-chart__cell-2"
                                      >
                                        {ui.text($.formatNumber(model.requests))}
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-3f54e5f47=""
                                        className="components-charts-model-distribution-chart__cell-2"
                                      >
                                        {ui.text($.formatTokens(model.total_tokens))}
                                      </td>
                                    }
                                    {
                                      <td
                                        data-s-3f54e5f47=""
                                        className="components-charts-model-distribution-chart__cell-3"
                                      >
                                        {ui.text($.formatPoints(model.actual_cost))}
                                      </td>
                                    }
                                    {$.showAccountCost ? (
                                      <td
                                        data-s-3f54e5f47=""
                                        className="components-charts-model-distribution-chart__cell-4"
                                      >
                                        {' $'}
                                        {ui.text($.formatCost(model.account_cost))}
                                      </td>
                                    ) : null}
                                    {
                                      <td
                                        data-s-3f54e5f47=""
                                        className="components-charts-model-distribution-chart__cell-5"
                                      >
                                        {' $'}
                                        {ui.text($.formatCost(model.cost))}
                                      </td>
                                    }
                                  </tr>
                                }
                                {$.expandedKey === `model-${model.model}` ? (
                                  <tr data-s-3f54e5f47="">
                                    {
                                      <td
                                        {...ui.dom({
                                          'data-s-3f54e5f47': '',
                                          colSpan: $.distributionColspan,
                                          className: 'components-charts-model-distribution-chart__cell-6',
                                        })}
                                      >
                                        {
                                          <UserBreakdownSubTable
                                            {...ui.props({
                                              'data-s-3f54e5f47': '',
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
        ) : $.activeView === 'model_distribution' ? (
          <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-10">
            {ui.text($.t('admin.dashboard.noDataAvailable'))}
          </div>
        ) : ctx.props.rankingLoading ? (
          <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-6">
            {<LoadingSpinner {...ui.props({ 'data-s-3f54e5f47': '' })} />}
          </div>
        ) : ctx.props.rankingError ? (
          <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-10">
            {ui.text($.t('admin.dashboard.failedToLoad'))}
          </div>
        ) : $.rankingDisplayItems.length > 0 && $.rankingChartData ? (
          <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-7">
            {
              <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-8">
                {
                  <D3DonutChart
                    {...ui.props({
                      'data-s-3f54e5f47': '',
                      data: $.rankingChartData,
                      options: $.rankingDoughnutOptions,
                    })}
                  />
                }
              </div>
            }
            {
              <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-9">
                {
                  <table data-s-3f54e5f47="" className="components-charts-model-distribution-chart__table">
                    {
                      <thead data-s-3f54e5f47="">
                        {
                          <tr data-s-3f54e5f47="" className="components-charts-model-distribution-chart__row">
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-2"
                              >
                                {ui.text($.t('admin.dashboard.spendingRankingUser'))}
                              </th>
                            }
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.spendingRankingRequests'))}
                              </th>
                            }
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.spendingRankingTokens'))}
                              </th>
                            }
                            {
                              <th
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__heading-3"
                              >
                                {ui.text($.t('admin.dashboard.spendingRankingSpend'))}
                              </th>
                            }
                          </tr>
                        }
                      </thead>
                    }
                    {
                      <tbody data-s-3f54e5f47="">
                        {ui.list($.rankingDisplayItems, (item, index) => (
                          <tr
                            key={item.isOther ? 'others' : `${item.user_id}-${index}`}
                            {...ui.dom({
                              'data-s-3f54e5f47': '',
                              className: [
                                'components-charts-model-distribution-chart__row-2',
                                item.isOther
                                  ? 'components-charts-model-distribution-chart__row-4'
                                  : 'components-charts-model-distribution-chart__row-3',
                              ],
                              onClick: () => {
                                item.isOther ? undefined : $.emit('ranking-click', item)
                              },
                            })}
                          >
                            {
                              <td
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__cell-7"
                              >
                                {
                                  <div
                                    data-s-3f54e5f47=""
                                    className="components-charts-model-distribution-chart__panel-11"
                                  >
                                    {
                                      <span
                                        data-s-3f54e5f47=""
                                        className="components-charts-model-distribution-chart__text-2"
                                      >
                                        {ui.text(item.isOther ? 'Σ' : `#${index + 1}`)}
                                      </span>
                                    }
                                    {
                                      <span
                                        {...ui.dom({
                                          'data-s-3f54e5f47': '',
                                          className: 'components-charts-model-distribution-chart__text-3',
                                          title: $.getRankingRowLabel(item),
                                        })}
                                      >
                                        {ui.text($.getRankingRowLabel(item))}
                                      </span>
                                    }
                                  </div>
                                }
                              </td>
                            }
                            {
                              <td
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__cell-2"
                              >
                                {ui.text($.formatNumber(item.requests))}
                              </td>
                            }
                            {
                              <td
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__cell-2"
                              >
                                {ui.text($.formatTokens(item.tokens))}
                              </td>
                            }
                            {
                              <td
                                data-s-3f54e5f47=""
                                className="components-charts-model-distribution-chart__cell-3"
                              >
                                {ui.text($.formatPoints(item.actual_cost))}
                              </td>
                            }
                          </tr>
                        ))}
                      </tbody>
                    }
                  </table>
                }
              </div>
            }
          </div>
        ) : (
          <div data-s-3f54e5f47="" className="components-charts-model-distribution-chart__panel-10">
            {ui.text($.t('admin.dashboard.noDataAvailable'))}
          </div>
        )}
      </div>
    )
  },
)
