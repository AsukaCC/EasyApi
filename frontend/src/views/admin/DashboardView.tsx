import { gatewayPaths, requestRecordQuery } from '@/router/gateway'
import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import { ref, computed, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import { useAppStore } from '@/stores/app'
import { scheduleIdle } from '@/utils/scheduleIdle'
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
import { formatPoints } from '@/utils/format'
import './DashboardView.css'

import * as ui from '@/ui/view'

export default ui.view('DashboardView', [], [], [], (_ctx) => {
  const { t } = useI18n()

  const appStore = useAppStore()
  const router = useRouter()
  const stats = ref<DashboardStats | null>(null)
  const loading = ref(false)
  const chartsLoading = ref(false)
  const userTrendLoading = ref(false)
  const rankingLoading = ref(false)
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
          padding: 15,
          font: {
            size: 11,
          },
        },
      },
      tooltip: {
        itemSort: (a: any, b: any) => {
          const aValue = typeof a?.raw === 'number' ? a.raw : Number(a?.parsed?.y ?? 0)
          const bValue = typeof b?.raw === 'number' ? b.raw : Number(b?.parsed?.y ?? 0)
          return bValue - aValue
        },
        callbacks: {
          label: (context: any) => {
            const value =
              userTrendMetric.value === 'actual_cost' ? formatPoints(context.raw) : formatTokens(context.raw)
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
              ? formatPoints(Number(value))
              : formatTokens(Number(value)),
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

  // Format helpers
  const formatTokens = (value: number | undefined): string => {
    if (value === undefined || value === null) return '0'
    if (value >= 1_000_000_000) {
      return `${(value / 1_000_000_000).toFixed(2)}B`
    } else if (value >= 1_000_000) {
      return `${(value / 1_000_000).toFixed(2)}M`
    } else if (value >= 1_000) {
      return `${(value / 1_000).toFixed(2)}K`
    }
    return value.toLocaleString()
  }

  const toFiniteNumber = (value: unknown): number => {
    const numberValue = Number(value)
    return Number.isFinite(numberValue) ? numberValue : 0
  }

  const formatNumber = (value: number | null | undefined): string => {
    return toFiniteNumber(value).toLocaleString()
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

  const formatDuration = (ms: number): string => {
    if (ms >= 1000) {
      return `${(ms / 1000).toFixed(2)}s`
    }
    return `${Math.round(ms)}ms`
  }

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
    // Auto-select granularity based on date range
    const start = new Date(range.startDate)
    const end = new Date(range.endDate)
    const daysDiff = Math.ceil((end.getTime() - start.getTime()) / (1000 * 60 * 60 * 24))

    // If range is 1 day, use hourly granularity
    if (daysDiff <= 1) {
      granularity.value = 'hour'
    } else {
      granularity.value = 'day'
    }

    loadChartData()
  }

  // Load data
  const loadDashboardSnapshot = async (includeStats: boolean, includeModelStats = false) => {
    const currentSeq = ++chartLoadSeq
    if (includeStats && !stats.value) {
      loading.value = true
    }
    chartsLoading.value = true
    try {
      const response = await adminAPI.dashboard.getSnapshotV2({
        start_date: startDate.value,
        end_date: endDate.value,
        timezone: browserTimezone,
        granularity: granularity.value,
        include_stats: includeStats,
        include_trend: true,
        include_model_stats: includeModelStats,
        include_group_stats: false,
        include_users_trend: false,
      })
      if (currentSeq !== chartLoadSeq) return
      if (includeStats && response.stats) {
        stats.value = response.stats
      }
      trendData.value = response.trend || []
      if (includeModelStats) {
        modelStats.value = response.models || []
      }
    } catch (error) {
      if (currentSeq !== chartLoadSeq) return
      appStore.showError(t('admin.dashboard.failedToLoad'))
      console.error('Error loading dashboard snapshot:', error)
    } finally {
      if (currentSeq === chartLoadSeq) {
        loading.value = false
        chartsLoading.value = false
      }
    }
  }

  const loadUsersTrend = async () => {
    const currentSeq = ++usersTrendLoadSeq
    userTrendLoading.value = true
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
    } catch (error) {
      if (currentSeq !== usersTrendLoadSeq) return
      console.error('Error loading users trend:', error)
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
    } catch (error) {
      if (currentSeq !== rankingLoadSeq) return
      console.error('Error loading user spending ranking:', error)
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

  const loadDashboardStats = async () => {
    await Promise.all([loadDashboardSnapshot(true, false), loadUsersTrend(), loadUserSpendingRanking()])
    scheduleIdle(() => {
      void loadModelDistribution()
    })
  }

  const loadModelDistribution = async () => {
    try {
      const response = await adminAPI.dashboard.getSnapshotV2({
        start_date: startDate.value,
        end_date: endDate.value,
        timezone: browserTimezone,
        granularity: granularity.value,
        include_stats: false,
        include_trend: false,
        include_model_stats: true,
        include_group_stats: false,
        include_users_trend: false,
      })
      modelStats.value = response.models || []
    } catch (error) {
      console.error('Error loading dashboard model distribution:', error)
    }
  }

  const loadChartData = async () => {
    await Promise.all([loadDashboardSnapshot(false, true), loadUsersTrend(), loadUserSpendingRanking()])
  }

  onMounted(() => {
    loadDashboardStats()
  })

  const $ = ui.bindings({
    loading,
    t,
    stats,
    formatNumber,
    formatTokens,
    formatPoints,
    formatCost,
    formatDuration,
    onDateRangeChange,
    startDate,
    endDate,
    loadDashboardStats,
    chartsLoading,
    granularityOptions,
    loadChartData,
    granularity,
    modelStats,
    rankingItems,
    rankingTotalActualCost,
    rankingTotalRequests,
    rankingTotalTokens,
    rankingLoading,
    rankingError,
    goToUserUsage,
    trendData,
    userTrendMetric,
    setUserTrendMetric,
    userTrendLoading,
    userTrendChartData,
    lineOptions,
  })
  return () => (
    <AppLayout>
      <AdminPageLayout table={false} slots={{
        filters: () => !$.loading && $.stats && (
          <>
            <span className="text-sm text-muted-foreground">{ui.text($.t('admin.dashboard.timeRange'))}</span>
            <DateRangePicker
              onChange={$.onDateRangeChange}
              startDate={$.startDate}
              onUpdateStartDate={(date: string) => { $.startDate = date }}
              endDate={$.endDate}
              onUpdateEndDate={(date: string) => { $.endDate = date }}
            />
            <Select className="w-36" ariaLabel={$.t('admin.dashboard.granularity')}
              options={$.granularityOptions} modelValue={$.granularity}
              onUpdateModelValue={(next: 'day' | 'hour') => { $.granularity = next }}
              onChange={$.loadChartData} />
          </>
        ),
        actions: () => !$.loading && $.stats && (
          <LiquidButton variant="outline" onClick={$.loadDashboardStats} disabled={$.chartsLoading}>
            <Icon name="refresh" size="sm" />{ui.text($.t('common.refresh'))}
          </LiquidButton>
        ),
      }}>
          {$.loading ? (
            <LoadingState variant="page" />
          ) : $.stats ? (
            <>
              {
                <div data-s-a634a10a6="" className="admin-stat-grid">
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-6">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'key',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__icon',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.apiKeys'))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-2">
                                  {ui.text($.stats.total_api_keys)}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-3">
                                  {ui.text($.stats.active_api_keys)} {ui.text($.t('common.active'))}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-7">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'server',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__icon-2',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.accounts'))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-2">
                                  {ui.text($.stats.total_accounts)}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-4">
                                  {
                                    <span data-s-a634a10a6="" className="views-admin-dashboard-view__text">
                                      {ui.text($.stats.normal_accounts)} {ui.text($.t('common.active'))}
                                    </span>
                                  }
                                  {$.stats.error_accounts > 0 ? (
                                    <span data-s-a634a10a6="" className="views-admin-dashboard-view__text-2">
                                      {ui.text($.stats.error_accounts)} {ui.text($.t('common.error'))}
                                    </span>
                                  ) : null}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-8">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'chart',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__text',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.todayRequests'))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-2">
                                  {ui.text($.stats.today_requests)}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-5">
                                  {ui.text($.t('common.total'))}
                                  {': '}
                                  {ui.text($.formatNumber($.stats.total_requests))}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-9">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'userPlus',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__icon-3',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.users'))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-6">
                                  {' +'}
                                  {ui.text($.stats.today_new_users)}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-5">
                                  {ui.text($.t('common.total'))}
                                  {': '}
                                  {ui.text($.formatNumber($.stats.total_users))}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-a634a10a6="" className="admin-stat-grid">
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-10">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'cube',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__icon-4',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.todayTokens'))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-2">
                                  {ui.text($.formatTokens($.stats.today_tokens))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-4">
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-a634a10a6': '',
                                        className: 'views-admin-dashboard-view__text',
                                        title: $.t('admin.dashboard.actual'),
                                      })}
                                    >
                                      {ui.text($.formatPoints($.stats.today_actual_cost))}
                                    </span>
                                  }
                                  {
                                    <span data-s-a634a10a6="" className="views-admin-dashboard-view__text-3">
                                      {' / '}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-a634a10a6': '',
                                        className: 'views-admin-dashboard-view__text-4',
                                        title: $.t('admin.dashboard.accountCost'),
                                      })}
                                    >
                                      {'$'}
                                      {ui.text($.formatCost($.stats.today_account_cost))}
                                    </span>
                                  }
                                  {
                                    <span data-s-a634a10a6="" className="views-admin-dashboard-view__text-3">
                                      {' / '}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-a634a10a6': '',
                                        className: 'views-admin-dashboard-view__text-3',
                                        title: $.t('admin.dashboard.standard'),
                                      })}
                                    >
                                      {'$'}
                                      {ui.text($.formatCost($.stats.today_cost))}
                                    </span>
                                  }
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-11">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'database',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__icon-5',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.totalTokens'))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-2">
                                  {ui.text($.formatTokens($.stats.total_tokens))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-4">
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-a634a10a6': '',
                                        className: 'views-admin-dashboard-view__text',
                                        title: $.t('admin.dashboard.actual'),
                                      })}
                                    >
                                      {ui.text($.formatPoints($.stats.total_actual_cost))}
                                    </span>
                                  }
                                  {
                                    <span data-s-a634a10a6="" className="views-admin-dashboard-view__text-3">
                                      {' / '}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-a634a10a6': '',
                                        className: 'views-admin-dashboard-view__text-4',
                                        title: $.t('admin.dashboard.accountCost'),
                                      })}
                                    >
                                      {'$'}
                                      {ui.text($.formatCost($.stats.total_account_cost))}
                                    </span>
                                  }
                                  {
                                    <span data-s-a634a10a6="" className="views-admin-dashboard-view__text-3">
                                      {' / '}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-a634a10a6': '',
                                        className: 'views-admin-dashboard-view__text-3',
                                        title: $.t('admin.dashboard.standard'),
                                      })}
                                    >
                                      {'$'}
                                      {ui.text($.formatCost($.stats.total_cost))}
                                    </span>
                                  }
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-12">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'bolt',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__icon-6',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-13">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.performance'))}
                                </p>
                              }
                              {
                                <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-14">
                                  {
                                    <p
                                      data-s-a634a10a6=""
                                      className="views-admin-dashboard-view__description-2"
                                    >
                                      {ui.text($.formatTokens($.stats.rpm))}
                                    </p>
                                  }
                                  {
                                    <span
                                      data-s-a634a10a6=""
                                      className="views-admin-dashboard-view__description-5"
                                    >
                                      {'RPM'}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-14">
                                  {
                                    <p
                                      data-s-a634a10a6=""
                                      className="views-admin-dashboard-view__description-7"
                                    >
                                      {ui.text($.formatTokens($.stats.tpm))}
                                    </p>
                                  }
                                  {
                                    <span
                                      data-s-a634a10a6=""
                                      className="views-admin-dashboard-view__description-5"
                                    >
                                      {'TPM'}
                                    </span>
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-4 card">
                      {
                        <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-5">
                          {
                            <div data-s-a634a10a6="" className="views-admin-dashboard-view__panel-15">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-a634a10a6': '',
                                    name: 'clock',
                                    size: 'md',
                                    className: 'views-admin-dashboard-view__icon-7',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-a634a10a6="">
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description">
                                  {ui.text($.t('admin.dashboard.avgResponse'))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-2">
                                  {ui.text($.formatDuration($.stats.average_duration_ms))}
                                </p>
                              }
                              {
                                <p data-s-a634a10a6="" className="views-admin-dashboard-view__description-5">
                                  {ui.text($.stats.active_users)}{' '}
                                  {ui.text($.t('admin.dashboard.activeUsers'))}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-a634a10a6="" className="page-stack">
                  {
                    <div className="grid min-w-0 gap-(--page-gap) xl:grid-cols-2">
                      {
                        <ModelDistributionChart
                          {...ui.props({
                            'data-s-a634a10a6': '',
                            modelStats: $.modelStats,
                            enableRankingView: true,
                            rankingItems: $.rankingItems,
                            rankingTotalActualCost: $.rankingTotalActualCost,
                            rankingTotalRequests: $.rankingTotalRequests,
                            rankingTotalTokens: $.rankingTotalTokens,
                            loading: $.chartsLoading,
                            rankingLoading: $.rankingLoading,
                            rankingError: $.rankingError,
                            startDate: $.startDate,
                            endDate: $.endDate,
                            onRankingClick: $.goToUserUsage,
                          })}
                        />
                      }
                      {
                        <TokenUsageTrend
                          {...ui.props({
                            'data-s-a634a10a6': '',
                            trendData: $.trendData,
                            loading: $.chartsLoading,
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <section data-s-a634a10a6="" className="dashboard-usage-chart card">
                      {
                        <div data-s-a634a10a6="" className="dashboard-usage-chart__header">
                          {
                            <h3 data-s-a634a10a6="" className="dashboard-usage-chart__title">
                              {ui.text($.t('admin.dashboard.recentUsage'))}
                              {' (Top 12) '}
                            </h3>
                          }
                          {
                            <div className="flex gap-1 rounded-lg bg-muted p-1">
                              {(['tokens', 'actual_cost'] as const).map(metric => (
                                <LiquidButton key={metric} type="button" size="sm"
                                  data-test={metric === 'tokens' ? 'user-trend-metric-tokens' : 'user-trend-metric-points'}
                                  variant={$.userTrendMetric === metric ? 'outline' : 'ghost'}
                                  aria-pressed={$.userTrendMetric === metric} onClick={() => $.setUserTrendMetric(metric)}>
                                  {ui.text($.t(metric === 'tokens' ? 'admin.dashboard.metricTokens' : 'admin.dashboard.metricActualCost'))}
                                </LiquidButton>
                              ))}
                            </div>
                          }
                        </div>
                      }
                      {
                        $.userTrendLoading ? (
                          <LoadingState variant="section" size="md" className="dashboard-usage-chart__state" />
                        ) : $.userTrendChartData ? (
                          $.userTrendChartData.map((data, index) => (
                            <div key={index} className="dashboard-usage-chart__body">
                              <D3LineChart className="dashboard-usage-chart__plot" data={data}
                                ariaLabel={$.t('admin.dashboard.recentUsage') + ' ' + (index + 1)} options={$.lineOptions} />
                            </div>
                          ))
                        ) : (
                          <div className="dashboard-usage-chart__state">{ui.text($.t('admin.dashboard.noDataAvailable'))}</div>
                        )
                      }
                    </section>
                  }
                </div>
              }
            </>
          ) : null}
      </AdminPageLayout>
    </AppLayout>
  )
})
