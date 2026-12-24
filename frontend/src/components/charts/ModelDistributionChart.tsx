import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@asukacc/liquid-sc/table'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { useThemeColors } from '@/composables/useThemeColors'
import { chartPalette } from './d3/chartPalette'
import Icon from '@/components/icons/Icon'
import UserBreakdownSubTable from './UserBreakdownSubTable'
import type { ModelStat, UserSpendingRankingItem, UserBreakdownItem } from '@/types'
import { getUserBreakdown } from '@/api/admin/dashboard'
import { formatUsagePoints } from '@/utils/format'
import './ModelDistributionChart.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ModelDistributionChart',
  [
    'modelStats',
    'enableRankingView',
    'showAccountCost',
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

    const theme = useThemeColors()
    const barColor = computed(() => chartPalette(theme.value.dark)[0])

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

    const modelValue = (model: ModelStat) => toFiniteNumber(props.metric === 'actual_cost' ? model.actual_cost : model.total_tokens)
    const modelTotal = computed(() => displayModelStats.value.reduce((sum, model) => sum + modelValue(model), 0))
    const rankingTotal = computed(() => rankingDisplayItems.value.reduce((sum, item) => sum + toFiniteNumber(item.actual_cost), 0))

    // A common zero baseline keeps the shares comparable without displacing the value columns.
    function share(label: string, value: number, total: number) {
      const percent = total > 0 ? Math.max(0, Math.min(100, value / total * 100)) : 0
      const detail = label + ': ' + value.toLocaleString(undefined, { maximumSignificantDigits: 15 }) + ' (' + percent.toFixed(1) + '%)'
      return (
        <Tooltip>
          <TooltipTrigger render={<span tabIndex={0} aria-label={detail} className="model-share" />}>
            <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
              <span className="block h-full rounded-full" style={{ width: percent + '%', backgroundColor: barColor.value }} />
            </span>
            <span className="w-12 text-end text-xs text-muted-foreground">{percent.toFixed(1)}%</span>
          </TooltipTrigger>
          <TooltipContent><span className="me-2 inline-block size-2 rounded-full" style={{ backgroundColor: barColor.value }} />{detail}</TooltipContent>
        </Tooltip>
      )
    }

    const $ = ui.bindings({ enableRankingView, activeView, t, emit })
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
        {(activeView.value === 'model_distribution' ? props.loading : props.rankingLoading) ? (
          <LoadingState variant="section" />
        ) : activeView.value === 'spending_ranking' && props.rankingError ? (
          <p role="alert" className="py-8 text-center text-sm text-destructive">{t('admin.dashboard.failedToLoad')}</p>
        ) : activeView.value === 'model_distribution' && displayModelStats.value.length > 0 ? (
          <Table glass={false} density="compact" stickyHeader containerClassName="mt-3 max-h-64" className="text-end tabular-nums">
            <TableHeader>
              <TableRow>
                <TableHead>{t('admin.dashboard.model')}</TableHead>
                <TableHead className="text-end">{t('admin.dashboard.requests')}</TableHead>
                <TableHead className="text-end">{t('admin.dashboard.tokens')}</TableHead>
                <TableHead className="text-end">{t('admin.dashboard.actual')}</TableHead>
                {showAccountCost.value && <TableHead className="text-end">{t('admin.dashboard.accountCost')}</TableHead>}
                <TableHead className="text-end">{t('admin.dashboard.standard')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {displayModelStats.value.map(model => {
                const expanded = expandedKey.value === 'model-' + model.model
                return (
                  <ui.Fragment key={model.model}>
                    <TableRow className={props.enableBreakdown ? 'cursor-pointer' : ''}
                      onClick={() => props.enableBreakdown && toggleBreakdown('model', model.model)}>
                      <TableCell className="text-start">
                        {props.enableBreakdown ? (
                          <LiquidButton type="button" variant="link" size="sm" aria-expanded={expanded}
                            className="h-auto max-w-52 justify-start p-0 text-xs" title={model.model}>
                            <Icon name={expanded ? 'chevronDown' : 'chevronRight'} size="xs" />
                            <span className="truncate">{model.model}</span>
                          </LiquidButton>
                        ) : <span className="block max-w-52 truncate font-semibold" title={model.model}>{model.model}</span>}
                        {share(model.model, modelValue(model), modelTotal.value)}
                      </TableCell>
                      <TableCell>{formatNumber(model.requests)}</TableCell>
                      <TableCell>{formatTokens(model.total_tokens)}</TableCell>
                      <TableCell>{formatUsagePoints(model.actual_cost)}</TableCell>
                      {showAccountCost.value && <TableCell>${formatCost(model.account_cost)}</TableCell>}
                      <TableCell>${formatCost(model.cost)}</TableCell>
                    </TableRow>
                    {expanded && (
                      <TableRow>
                        <TableCell colSpan={distributionColspan.value} className="text-start">
                          <UserBreakdownSubTable items={breakdownItems.value} loading={breakdownLoading.value} showAccountCost={showAccountCost.value} />
                        </TableCell>
                      </TableRow>
                    )}
                  </ui.Fragment>
                )
              })}
            </TableBody>
          </Table>
        ) : activeView.value === 'spending_ranking' && rankingDisplayItems.value.length > 0 ? (
          <Table glass={false} density="compact" stickyHeader containerClassName="mt-3 max-h-64" className="text-end tabular-nums">
            <TableHeader>
              <TableRow>
                <TableHead>{t('admin.dashboard.spendingRankingUser')}</TableHead>
                <TableHead className="text-end">{t('admin.dashboard.spendingRankingRequests')}</TableHead>
                <TableHead className="text-end">{t('admin.dashboard.spendingRankingTokens')}</TableHead>
                <TableHead className="text-end">{t('admin.dashboard.spendingRankingSpend')}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rankingDisplayItems.value.map((item, index) => (
                <TableRow key={item.isOther ? 'others' : item.user_id} className={item.isOther ? '' : 'cursor-pointer'}
                  onClick={() => !item.isOther && emit('ranking-click', item)}>
                  <TableCell className="text-start">
                    {item.isOther ? getRankingRowLabel(item) : (
                      <LiquidButton type="button" variant="link" size="sm" className="h-auto max-w-52 p-0 text-xs" title={getRankingRowLabel(item)}>
                        <span className="truncate">#{index + 1} {getRankingRowLabel(item)}</span>
                      </LiquidButton>
                    )}
                    {share(getRankingRowLabel(item), toFiniteNumber(item.actual_cost), rankingTotal.value)}
                  </TableCell>
                  <TableCell>{formatNumber(item.requests)}</TableCell>
                  <TableCell>{formatTokens(item.tokens)}</TableCell>
                  <TableCell>{formatUsagePoints(item.actual_cost)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        ) : (
          <p className="py-8 text-center text-sm text-muted-foreground">{t('admin.dashboard.noDataAvailable')}</p>
        )}
      </div>
    )
  },
)
