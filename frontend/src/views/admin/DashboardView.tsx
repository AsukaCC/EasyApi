import { useInitialLoading, usePageLoading } from '@/composables/usePageLoading'
import { gatewayPaths, requestRecordQuery } from '@/router/gateway'
import { observer } from 'mobx-react-lite'
import { DashboardStat, TokenSummary } from '@/components/dashboard/DashboardStats'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import { ref, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import { adminAPI } from '@/api/admin'
import type {
  DashboardStats,
  TrendDataPoint,
  ModelStat,
  UserUsageTrendPoint,
  UserSpendingRankingItem,
} from '@/types'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import LoadingState from '@/components/common/LoadingState'
import Icon from '@/components/icons/Icon'
import DateRangePicker from '@/components/common/DateRangePicker'
import Select from '@/components/common/Select'
import ModelDistributionChart from '@/components/charts/ModelDistributionChart'
import TokenUsageTrend from '@/components/charts/TokenUsageTrend'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import { useThemeColors } from '@/composables/useThemeColors'
import { chartPalette } from '@/components/charts/d3/chartPalette'
import type { D3LineTooltipItem } from '@/components/charts/d3/chartTypes'
import { formatDashboardCost, trendTimeTicks } from '@/components/dashboard/format'
import { formatCompactNumber, formatUsagePoints } from '@/utils/format'
import * as ui from '@/ui/view'
import './DashboardView.css'

const Overview = observer(function Overview({ stats }: { stats: DashboardStats }) {
  const { t } = useI18n()
  const duration = stats.average_duration_ms
  const performance = [
    ['RPM', formatCompactNumber(stats.rpm)],
    ['TPM', formatCompactNumber(stats.tpm)],
    [t('admin.dashboard.avgResponse'), duration >= 1000 ? (duration / 1000).toFixed(2) + 's' : Math.round(duration) + 'ms'],
    [t('admin.dashboard.activeUsers'), stats.active_users.toLocaleString()],
  ] as const

  return (
    <>
      <div className="home-stats grid gap-3">
        <DashboardStat icon="key" label={t('admin.dashboard.apiKeys')} value={stats.total_api_keys.toLocaleString()}>
          <span className="size-1.5 rounded-full bg-emerald-500" />
          {stats.active_api_keys.toLocaleString()} {t('common.active')}
        </DashboardStat>
        <DashboardStat icon="server" label={t('admin.dashboard.accounts')} value={stats.total_accounts.toLocaleString()}>
          <span className="size-1.5 rounded-full bg-emerald-500" />
          {stats.normal_accounts.toLocaleString()} {t('common.active')}
          {stats.error_accounts > 0 && (
            <span className="text-destructive">{stats.error_accounts.toLocaleString()} {t('common.error')}</span>
          )}
        </DashboardStat>
        <DashboardStat icon="chartBar" label={t('admin.dashboard.todayRequests')} value={stats.today_requests.toLocaleString()}>
          {t('admin.dashboard.totalRequests')} {stats.total_requests.toLocaleString()}
        </DashboardStat>
        <DashboardStat icon="users" label={t('admin.dashboard.users')} value={stats.total_users.toLocaleString()}>
          {t('admin.dashboard.newUsersToday')} <span className="text-success">+{stats.today_new_users.toLocaleString()}</span>
        </DashboardStat>
      </div>
      <div className="home-tokens grid gap-3">
        {(['today', 'total'] as const).map(period => (
          <TokenSummary key={period} stats={stats} period={period}>
            <div className="flex flex-wrap justify-between gap-x-3 gap-y-1 border-t border-border pt-2.5 text-xs text-muted-foreground">
              <span>{t('usage.accountCost')} <strong className="font-medium text-foreground">
                {formatDashboardCost(stats[`${period}_account_cost`])}
              </strong></span>
              <span>{t('usage.standardCost')} <strong className="font-medium text-foreground">
                {formatDashboardCost(stats[`${period}_cost`])}
              </strong></span>
            </div>
          </TokenSummary>
        ))}
      </div>
      <LiquidCard glass={false} className="gap-0 p-3.5 sm:px-5">
        <dl aria-label={t('admin.dashboard.performance')} className="admin-performance grid gap-y-3 tabular-nums">
          {performance.map(([label, value]) => (
            <div key={label} className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-2">
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="break-words text-sm font-semibold">{value}</dd>
            </div>
          ))}
        </dl>
      </LiquidCard>
    </>
  )
})

export default ui.view('DashboardView', [], [], [], () => {
  const { t } = useI18n()

  const router = useRouter()
  const stats = ref<DashboardStats | null>(null)
  const chartError = ref(false)
  const userTrendError = ref(false)
  const chartsLoading = ref(true)
  const userTrendLoading = ref(true)
  const initialTrend = useInitialLoading(() => userTrendLoading.value)
  const rankingLoading = ref(true)
  const rankingError = ref(false)

  // Chart data
  const trendData = ref<TrendDataPoint[]>([])
  const modelStats = ref<ModelStat[]>([])
  const userTrend = ref<UserUsageTrendPoint[]>([])
  type UserTrendMetric = 'tokens' | 'actual_cost'
  const userTrendMetric = ref<UserTrendMetric>('tokens')
  const rankingItems = ref<UserSpendingRankingItem[]>([])
  const rankingTotalActualCost = ref(0)
  const rankingTotalRequests = ref(0)
  const rankingTotalTokens = ref(0)
  let chartLoadSeq = 0
  let usersTrendLoadSeq = 0
  let rankingLoadSeq = 0
  const rankingLimit = 12
  const browserTimezone = Intl.DateTimeFormat().resolvedOptions().timeZone

  // Helper function to format date in local timezone
  const formatLocalDate = (date: Date): string => {
    return formatDateValue(date, 'YYYY-MM-DD')
  }

  const getLast24HoursRangeDates = (): { start: string; end: string } => {
    const end = new Date()
    const start = new Date(end.getTime() - 24 * 60 * 60 * 1000)
    return {
      start: formatLocalDate(start),
      end: formatLocalDate(end),
    }
  }

  // Date range
  const granularity = ref<'day' | 'hour'>('hour')
  const defaultRange = getLast24HoursRangeDates()
  const startDate = ref(defaultRange.start)
  const endDate = ref(defaultRange.end)

  // Granularity options for Select component
  const granularityOptions = computed(() => [
    { value: 'day', label: t('admin.dashboard.day') },
    { value: 'hour', label: t('admin.dashboard.hour') },
  ])

  const themeColors = useThemeColors()

  const chartColors = computed(() => ({
    text: themeColors.value.textTertiary,
    grid: themeColors.value.grid,
  }))

  // Line chart options (for user trend chart)
  const lineOptions = computed(() => ({
    responsive: true,
    maintainAspectRatio: false,
    interaction: {
      intersect: false,
      mode: 'index' as const,
    },
    plugins: {
      legend: {
        position: 'top' as const,
        labels: {
          color: chartColors.value.text,
          usePointStyle: true,
          pointStyle: 'circle',
          padding: 8,
          font: {
            size: 11,
          },
        },
      },
      tooltip: {
        itemSort: (a: D3LineTooltipItem, b: D3LineTooltipItem) => Number(b.raw) - Number(a.raw),
        callbacks: {
          label: (context: D3LineTooltipItem) => {
            const value =
              userTrendMetric.value === 'actual_cost' ? formatUsagePoints(context.raw) : formatCompactNumber(context.raw ?? 0)
            return `${context.dataset.label}: ${value}`
          },
        },
      },
    },
    scales: {
      x: {
        grid: {
          color: chartColors.value.grid,
        },
        ticks: {
          ...trendTimeTicks(userTrendChartData.value?.[0]?.labels ?? []),
          color: chartColors.value.text,
          font: {
            size: 10,
          },
        },
      },
      y: {
        grid: {
          color: chartColors.value.grid,
        },
        ticks: {
          color: chartColors.value.text,
          font: {
            size: 10,
          },
          callback: (value: string | number) =>
            userTrendMetric.value === 'actual_cost'
              ? formatUsagePoints(Number(value))
              : formatCompactNumber(Number(value)),
        },
      },
    },
  }))

  // User trend chart data
  const userTrendChartData = computed(() => {
    if (!userTrend.value?.length) return null

    const getDisplayName = (point: UserUsageTrendPoint): string => {
      const username = point.username?.trim()
      if (username) {
        return username
      }

      const email = point.email?.trim()
      if (email) {
        return email
      }

      return t('admin.redeem.userPrefix', { id: point.user_id })
    }

    // Group by user_id to avoid merging different users with the same display name
    const userGroups = new Map<string, { name: string; data: Map<string, number> }>()
    const allDates = new Set<string>()

    userTrend.value.forEach((point) => {
      allDates.add(point.date)
      const key = point.user_id
      if (!userGroups.has(key)) {
        userGroups.set(key, { name: getDisplayName(point), data: new Map() })
      }
      userGroups
        .get(key)!
        .data.set(point.date, userTrendMetric.value === 'actual_cost' ? point.actual_cost : point.tokens)
    })

    const sortedDates = Array.from(allDates).sort()
    const colors = chartPalette(themeColors.value.dark)

    const datasets = Array.from(userGroups.values()).map((group, idx) => ({
      label: group.name,
      data: sortedDates.map((date) => group.data.get(date) || 0),
      borderColor: colors[idx % colors.length],
      backgroundColor: `${colors[idx % colors.length]}20`,
      fill: false,
      tension: 0.3,
    }))

    // Keep all twelve users, with at most one line per palette entry in each plot.
    const plots = []
    for (let start = 0; start < datasets.length; start += colors.length) {
      plots.push({ labels: sortedDates, datasets: datasets.slice(start, start + colors.length) })
    }
    return plots
  })

  const goToUserUsage = (item: UserSpendingRankingItem) => {
    void router.push({
      path: gatewayPaths.traffic,
      query: {
        ...requestRecordQuery('regular'),
        user_id: String(item.user_id),
        start_date: startDate.value,
        end_date: endDate.value,
      },
    })
  }

  // Date range change handler
  const onDateRangeChange = (range: { startDate: string; endDate: string; preset: string | null }) => {
    startDate.value = range.startDate
    endDate.value = range.endDate
    const start = new Date(range.startDate)
    const end = new Date(range.endDate)
    const daysDiff = Math.ceil((end.getTime() - start.getTime()) / (1000 * 60 * 60 * 24))

    // If range is 1 day, use hourly granularity
    if (daysDiff <= 1) {
      granularity.value = 'hour'
    } else {
      granularity.value = 'day'
    }

    refresh(false)
  }

  const loadDashboardSnapshot = async (includeStats: boolean) => {
    const currentSeq = ++chartLoadSeq
    chartError.value = false
    chartsLoading.value = true
    try {
      const response = await adminAPI.dashboard.getSnapshotV2({
        start_date: startDate.value,
        end_date: endDate.value,
        timezone: browserTimezone,
        granularity: granularity.value,
        include_stats: includeStats,
        include_trend: true,
        include_model_stats: true,
        include_group_stats: false,
        include_users_trend: false,
      })
      if (currentSeq !== chartLoadSeq) return
      if (includeStats) {
        if (!response.stats) {
          chartError.value = true
          return
        }
        stats.value = response.stats
      }
      trendData.value = response.trend ?? []
      modelStats.value = response.models ?? []
    } catch {
      if (currentSeq === chartLoadSeq) chartError.value = true
    } finally {
      if (currentSeq === chartLoadSeq) chartsLoading.value = false
    }
  }

  const loadUsersTrend = async () => {
    const currentSeq = ++usersTrendLoadSeq
    userTrendLoading.value = true
    userTrendError.value = false
    try {
      const response = await adminAPI.dashboard.getUserUsageTrend({
        start_date: startDate.value,
        end_date: endDate.value,
        timezone: browserTimezone,
        granularity: granularity.value,
        limit: 12,
        metric: userTrendMetric.value,
      })
      if (currentSeq !== usersTrendLoadSeq) return
      userTrend.value = response.trend || []
    } catch {
      if (currentSeq !== usersTrendLoadSeq) return
      userTrendError.value = true
      userTrend.value = []
    } finally {
      if (currentSeq === usersTrendLoadSeq) {
        userTrendLoading.value = false
      }
    }
  }

  const setUserTrendMetric = (metric: UserTrendMetric) => {
    if (userTrendMetric.value === metric) return
    userTrendMetric.value = metric
    void loadUsersTrend()
  }

  const loadUserSpendingRanking = async () => {
    const currentSeq = ++rankingLoadSeq
    rankingLoading.value = true
    rankingError.value = false
    try {
      const response = await adminAPI.dashboard.getUserSpendingRanking({
        start_date: startDate.value,
        end_date: endDate.value,
        timezone: browserTimezone,
        limit: rankingLimit,
      })
      if (currentSeq !== rankingLoadSeq) return
      rankingItems.value = response.ranking || []
      rankingTotalActualCost.value = response.total_actual_cost || 0
      rankingTotalRequests.value = response.total_requests || 0
      rankingTotalTokens.value = response.total_tokens || 0
    } catch {
      if (currentSeq !== rankingLoadSeq) return
      rankingItems.value = []
      rankingTotalActualCost.value = 0
      rankingTotalRequests.value = 0
      rankingTotalTokens.value = 0
      rankingError.value = true
    } finally {
      if (currentSeq === rankingLoadSeq) {
        rankingLoading.value = false
      }
    }
  }

  // One snapshot keeps the distribution and trend on the same date range.
  function refresh(includeStats = true) {
    void loadDashboardSnapshot(includeStats || !stats.value)
    void loadUsersTrend()
    void loadUserSpendingRanking()
  }

  onMounted(() => refresh())
  onUnmounted(() => {
    chartLoadSeq++
    usersTrendLoadSeq++
    rankingLoadSeq++
  })

  const busy = computed(() => chartsLoading.value || userTrendLoading.value || rankingLoading.value)

  usePageLoading(busy)

  function failure(retry: () => void) {
    return (
      <div role="alert" className="flex min-h-32 flex-wrap items-center justify-center gap-3 text-sm text-destructive">
        {t('admin.dashboard.failedToLoad')}
        <LiquidButton type="button" variant="outline" size="sm" onClick={retry}>{t('common.retry')}</LiquidButton>
      </div>
    )
  }

  return () => (
    <AppLayout>
      <div className="admin-home min-w-0">
        <AdminPageLayout table={false} slots={{
          filters: () => (
            <>
              <DateRangePicker startDate={startDate.value} endDate={endDate.value}
                onUpdateStartDate={(date: string) => { startDate.value = date }}
                onUpdateEndDate={(date: string) => { endDate.value = date }}
                onChange={onDateRangeChange} />
              <Select className="w-32" ariaLabel={t('admin.dashboard.granularity')}
                options={granularityOptions.value} modelValue={granularity.value}
                onUpdateModelValue={(next: 'day' | 'hour') => { granularity.value = next }}
                onChange={() => refresh(false)} />
            </>
          ),
          actions: () => (
            <LiquidButton type="button" size="icon-sm" variant="outline" disabled={busy.value}
              onClick={() => refresh()} aria-label={t('common.refresh')} title={t('common.refresh')}>
              <Icon name="refresh" size="sm" className={busy.value ? 'animate-spin' : ''} />
            </LiquidButton>
          ),
        }}>
          {stats.value ? <Overview stats={stats.value} /> : !chartError.value && <LoadingState variant="section" />}
          <LiquidCard glass={false} className="min-w-0 gap-4 p-3.5 sm:p-5">
            {chartError.value ? failure(() => refresh()) : (
              <div className="admin-report">
                <TokenUsageTrend embedded trendData={trendData.value} loading={chartsLoading.value} />
                <ModelDistributionChart embedded modelStats={modelStats.value} enableRankingView
                  rankingItems={rankingItems.value} rankingTotalActualCost={rankingTotalActualCost.value}
                  rankingTotalRequests={rankingTotalRequests.value} rankingTotalTokens={rankingTotalTokens.value}
                  loading={chartsLoading.value} rankingLoading={rankingLoading.value} rankingError={rankingError.value}
                  startDate={startDate.value} endDate={endDate.value} onRankingClick={goToUserUsage} />
              </div>
            )}
          </LiquidCard>
          <LiquidCard glass={false} className="min-w-0 gap-4 p-3.5 sm:p-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h2 className="text-base font-semibold">{t('admin.dashboard.userUsageTrend')}</h2>
              <div className="flex gap-1 rounded-lg bg-muted p-1">
                {(['tokens', 'actual_cost'] as const).map(metric => (
                  <LiquidButton key={metric} type="button" size="sm" variant="ghost"
                    data-test={metric === 'tokens' ? 'user-trend-metric-tokens' : 'user-trend-metric-points'}
                    aria-pressed={userTrendMetric.value === metric}
                    className="px-2.5 text-xs aria-pressed:bg-card aria-pressed:text-primary aria-pressed:shadow-xs"
                    onClick={() => setUserTrendMetric(metric)}>
                    {t(metric === 'tokens' ? 'admin.dashboard.metricTokens' : 'admin.dashboard.metricActualCost')}
                  </LiquidButton>
                ))}
              </div>
            </div>
            {initialTrend.value ? <LoadingState variant="section" /> : userTrendError.value ? failure(loadUsersTrend)
              : userTrendChartData.value ? userTrendChartData.value.map((data, index) => (
                <div key={index} className="dashboard-usage-chart__body">
                  <D3LineChart data={data} ariaLabel={t('admin.dashboard.recentUsage') + ' ' + (index + 1)}
                    options={lineOptions.value} />
                </div>
              )) : (
                <div className="dashboard-empty">
                  <Icon name="chartBar" size="lg" />
                  {t('admin.dashboard.noDataAvailable')}
                </div>
              )}
          </LiquidCard>
        </AdminPageLayout>
      </div>
    </AppLayout>
  )
})
