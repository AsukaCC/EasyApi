import { useInitialLoading } from '@/composables/usePageLoading'
import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onUnmounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@asukacc/liquid-sc/table'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { useThemeColors } from '@/composables/useThemeColors'
import { chartPalette } from './d3/chartPalette'
import Icon from '@/components/icons/Icon'
import UserBreakdownSubTable from './UserBreakdownSubTable'
import type { ModelStat, UserSpendingRankingItem, UserBreakdownItem } from '@/types'
import { getUserBreakdown } from '@/api/admin/dashboard'
import { formatDashboardCost as formatCost } from '@/components/dashboard/format'
import { formatUsagePoints } from '@/utils/format'
import './ModelDistributionChart.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ModelDistributionChart',
  [
    'modelStats',
    'enableRankingView',
    'embedded',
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
      embedded?: boolean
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
      embedded: false,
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

    const breakdownError = ref(false)
    let breakdownSequence = 0

    function closeBreakdown() {
      breakdownSequence++
      expandedKey.value = null
      breakdownItems.value = []
      breakdownError.value = false
      breakdownLoading.value = false
    }

    watch(() => [props.startDate, props.endDate, props.source, props.embedded && props.loading], closeBreakdown)
    onUnmounted(() => { breakdownSequence++ })

    const toggleBreakdown = (id: string) => {
      if (expandedKey.value === id) closeBreakdown()
      else void loadBreakdown(id)
    }

    async function loadBreakdown(id: string) {
      const seq = ++breakdownSequence
      expandedKey.value = id
      breakdownError.value = false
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
        if (seq === breakdownSequence) breakdownItems.value = res.users || []
      } catch {
        if (seq === breakdownSequence) breakdownError.value = true
      } finally {
        if (seq === breakdownSequence) breakdownLoading.value = false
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
    const initialLoading = useInitialLoading(() => props.loading)
    const rankingInitialLoading = useInitialLoading(() => props.rankingLoading)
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

    function choices<K extends string>(options: readonly (readonly [K, string])[], current: K | undefined, select: (key: K) => void) {
      return (
        <div className="flex min-w-0 max-w-full flex-wrap gap-1 rounded-lg bg-muted p-1">
          {options.map(([key, label]) => (
            <LiquidButton key={key} type="button" variant="ghost" size="sm" aria-pressed={current === key}
              className={'h-auto min-w-0 max-w-full flex-1 whitespace-normal px-2 py-1.5 text-xs ' +
                (current === key ? 'bg-card text-primary shadow-xs' : 'text-muted-foreground')}
              onClick={() => select(key)}>
              {label}
            </LiquidButton>
          ))}
        </div>
      )
    }

    function costs(item: ModelStat | UserBreakdownItem) {
      return (
        <div className="flex flex-wrap justify-between gap-x-2 gap-y-1 text-xs text-muted-foreground">
          {showAccountCost.value && <span>{t('admin.dashboard.accountCost')} ${formatCost(item.account_cost)}</span>}
          <span>{t('admin.dashboard.standard')} ${formatCost(item.cost)}</span>
        </div>
      )
    }

    function compactBreakdown(model: ModelStat) {
      return (
        <div className="space-y-2 px-2.5 py-2 text-xs">
          {costs(model)}
          {breakdownLoading.value ? <LoadingState variant="section" /> : breakdownError.value ? (
            <div role="alert" className="flex flex-wrap items-center justify-between gap-1 text-destructive">
              {t('admin.dashboard.failedToLoad')}
              <LiquidButton type="button" variant="outline" size="sm" onClick={() => loadBreakdown(model.model)}>
                {t('common.retry')}
              </LiquidButton>
            </div>
          ) : !breakdownItems.value.length ? (
            <p className="text-center text-muted-foreground">{t('admin.dashboard.noDataAvailable')}</p>
          ) : (
            <ul>
              {breakdownItems.value.map(user => (
                <li key={user.user_id} className="space-y-1 border-t border-border py-2">
                  <div className="flex items-center justify-between gap-2 font-medium">
                    <span className="truncate" title={user.email}>{user.email || t('admin.redeem.userPrefix', { id: user.user_id })}</span>
                    <span className="shrink-0">{formatUsagePoints(user.actual_cost)}</span>
                  </div>
                  <div className="flex flex-wrap justify-between gap-x-2 text-muted-foreground">
                    <span>{t('admin.dashboard.requests')} {formatNumber(user.requests)}</span>
                    <span>{formatTokens(user.total_tokens)} Token</span>
                  </div>
                  {costs(user)}
                </li>
              ))}
            </ul>
          )}
        </div>
      )
    }

    function summaryRow(label: string, item: ModelStat | RankingDisplayItem, rank?: number) {
      const model = 'model' in item
      const primaryTokens = model && props.metric !== 'actual_cost'
      const tokens = formatTokens(model ? item.total_tokens : item.tokens) + ' Token'
      const points = formatUsagePoints(item.actual_cost)
      const value = model ? modelValue(item) : toFiniteNumber(item.actual_cost)
      const total = model ? modelTotal.value : rankingTotal.value
      const percent = total ? 100 * value / total : 0
      const expandable = model && props.enableBreakdown
      const expanded = expandable && expandedKey.value === item.model
      return (
        <LiquidButton type="button" variant="ghost" title={label} disabled={model ? !expandable : item.isOther}
          className="h-auto w-full min-w-0 flex-col items-stretch gap-1.5 rounded-lg p-2.5 text-left pointer-coarse:h-auto pointer-coarse:px-2.5 aria-expanded:bg-primary/10 disabled:opacity-100"
          aria-expanded={expandable ? expanded : undefined}
          onClick={() => model ? toggleBreakdown(item.model) : emit('ranking-click', item)}>
          <span className="flex min-w-0 items-center gap-1.5 text-xs">
            {expandable && <Icon name={expanded ? 'chevronDown' : 'chevronRight'} size="xs" />}
            <span className="truncate font-semibold">{rank && '#' + rank + ' '}{label}</span>
            <span className="ms-auto shrink-0">{primaryTokens ? tokens : points}</span>
          </span>
          <span className="h-1.5 overflow-hidden rounded-full bg-muted">
            <span className="block h-full rounded-full bg-primary" style={{ width: percent + '%' }} />
          </span>
          <span className="flex flex-wrap justify-between gap-x-2 text-xs text-muted-foreground">
            <span>{t('admin.dashboard.requests')} {formatNumber(item.requests)}</span>
            <span>{primaryTokens ? points : tokens}</span>
            <span>{percent.toFixed(1)}%</span>
          </span>
        </LiquidButton>
      )
    }

    function embeddedList() {
      const models = activeView.value === 'model_distribution'
      const empty = models ? !displayModelStats.value.length : !rankingDisplayItems.value.length
      const loading = models ? initialLoading.value : rankingInitialLoading.value

      return (
        <section className="admin-report__distribution">
          {choices([
            ['model_distribution', t('admin.dashboard.viewModelDistribution')],
            ['spending_ranking', t('admin.dashboard.viewSpendingRanking')],
          ] as const, activeView.value, key => { activeView.value = key })}
          {loading ? <LoadingState variant="section" /> : !models && props.rankingError ? (
            <p role="alert" className="py-8 text-center text-sm text-destructive">{t('admin.dashboard.failedToLoad')}</p>
          ) : empty ? (
            <div className="dashboard-empty">
              <Icon name={models ? 'cube' : 'users'} size="lg" />
              {t('admin.dashboard.noDataAvailable')}
            </div>
          ) : (
            <div className="admin-report__list tabular-nums" key={activeView.value}>
              {models ? displayModelStats.value.map(model => (
                <div key={model.model}>
                  {summaryRow(model.model || '—', model)}
                  {expandedKey.value === model.model && compactBreakdown(model)}
                </div>
              )) : rankingDisplayItems.value.map((item, index) => (
                <div key={item.isOther ? 'others' : item.user_id}>
                  {summaryRow(getRankingRowLabel(item), item, item.isOther ? undefined : index + 1)}
                </div>
              ))}
            </div>
          )}
        </section>
      )
    }

    return () => props.embedded ? embeddedList() : (
      <div className="card min-w-0 p-4 sm:p-5">
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
          <h3 className="text-sm font-semibold">
            {t(!enableRankingView.value || activeView.value === 'model_distribution'
              ? 'admin.dashboard.modelDistribution' : 'admin.dashboard.spendingRankingTitle')}
          </h3>
          <div className="flex min-w-0 max-w-full flex-wrap items-center justify-end gap-2">
            {props.showSourceToggle && choices([
              ['requested', t('usage.requestedModel')], ['upstream', t('usage.upstreamModel')], ['mapping', t('usage.mapping')],
            ] as const, props.source, key => emit('update:source', key))}
            {props.showMetricToggle && choices([
              ['tokens', t('admin.dashboard.metricTokens')], ['actual_cost', t('admin.dashboard.metricActualCost')],
            ] as const, props.metric, key => emit('update:metric', key))}
            {enableRankingView.value && choices([
              ['model_distribution', t('admin.dashboard.viewModelDistribution')], ['spending_ranking', t('admin.dashboard.viewSpendingRanking')],
            ] as const, activeView.value, key => { activeView.value = key })}
          </div>
        </div>
        {(activeView.value === 'model_distribution' ? initialLoading.value : rankingInitialLoading.value) ? (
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
                const expanded = expandedKey.value === model.model
                return (
                  <ui.Fragment key={model.model}>
                    <TableRow className={props.enableBreakdown ? 'cursor-pointer' : ''}
                      onClick={() => props.enableBreakdown && toggleBreakdown(model.model)}>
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
