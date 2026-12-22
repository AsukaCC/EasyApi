import { LiquidButton } from '@/components/liquid'
import { computed, onMounted, onUnmounted, ref, watch } from '@/ui/state'
import { useDebounceFn, useIntervalFn } from '@/ui/browser'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import Icon from '@/components/icons/Icon'
import {
  opsAPI,
  type OpsDashboardOverview,
  type OpsErrorDistributionResponse,
  type OpsErrorTrendResponse,
  type OpsLatencyHistogramResponse,
  type OpsThroughputTrendResponse,
  type OpsMetricThresholds,
} from '@/api/admin/ops'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import OpsDashboardHeader from './components/OpsDashboardHeader'
import OpsDashboardSkeleton from './components/OpsDashboardSkeleton'
import OpsConcurrencyCard from './components/OpsConcurrencyCard'
import OpsErrorDetailModal from './components/OpsErrorDetailModal'
import OpsErrorDistributionChart from './components/OpsErrorDistributionChart'
import OpsErrorDetailsModal from './components/OpsErrorDetailsModal'
import OpsErrorTrendChart from './components/OpsErrorTrendChart'
import OpsLatencyChart from './components/OpsLatencyChart'
import OpsThroughputTrendChart from './components/OpsThroughputTrendChart'
import OpsSwitchRateTrendChart from './components/OpsSwitchRateTrendChart'
import OpsAlertEventsCard from './components/OpsAlertEventsCard'
import OpsOpenAITokenStatsCard from './components/OpsOpenAITokenStatsCard'
import OpsSystemLogTable from './components/OpsSystemLogTable'
import OpsRequestDetailsModal, { type OpsRequestDetailsPreset } from './components/OpsRequestDetailsModal'
import OpsSettingsDialog from './components/OpsSettingsDialog'
import OpsAlertRulesCard from './components/OpsAlertRulesCard'
import './OpsDashboard.css'

import * as ui from '@/ui/view'

export default ui.view('OpsDashboard', [], [], [], (_ctx) => {
  const route = useRoute()
  const router = useRouter()
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const { t } = useI18n()

  const opsEnabled = computed(() => adminSettingsStore.opsMonitoringEnabled)

  type TimeRange = '5m' | '30m' | '1h' | '6h' | '24h' | 'custom'
  const allowedTimeRanges = new Set<TimeRange>(['5m', '30m', '1h', '6h', '24h', 'custom'])

  type QueryMode = 'auto' | 'raw' | 'preagg'
  const allowedQueryModes = new Set<QueryMode>(['auto', 'raw', 'preagg'])

  type OpsModuleTab = 'overview' | 'analysis' | 'alerts' | 'logs'
  const allowedModuleTabs = new Set<OpsModuleTab>(['overview', 'analysis', 'alerts', 'logs'])
  const activeTab = ref<OpsModuleTab>('overview')
  const moduleTabs = computed(() => [
    { value: 'overview' as const, label: t('admin.ops.moduleTabs.overview'), icon: 'grid' as const },
    { value: 'analysis' as const, label: t('admin.ops.moduleTabs.analysis'), icon: 'chart' as const },
    { value: 'alerts' as const, label: t('admin.ops.moduleTabs.alerts'), icon: 'bell' as const },
    { value: 'logs' as const, label: t('admin.ops.moduleTabs.logs'), icon: 'terminal' as const },
  ])

  function selectTab(tab: OpsModuleTab) {
    if (activeTab.value === tab) return
    activeTab.value = tab
    syncQueryToRoute()
  }

  const loading = ref(true)
  const hasLoadedOnce = ref(false)
  const errorMessage = ref('')
  const lastUpdated = ref<Date | null>(new Date())

  const timeRange = ref<TimeRange>('1h')
  const platform = ref<string>('')
  const groupId = ref<string | null>(null)
  const queryMode = ref<QueryMode>('auto')
  const customStartTime = ref<string | null>(null)
  const customEndTime = ref<string | null>(null)
  const switchTrendWindowHours = 5
  const switchTrendTimeRange = `${switchTrendWindowHours}h`
  const switchTrendWindowMs = switchTrendWindowHours * 60 * 60 * 1000

  const QUERY_KEYS = {
    timeRange: 'tr',
    platform: 'platform',
    groupId: 'group_id',
    queryMode: 'mode',
    tab: 'tab',
    fullscreen: 'fullscreen',

    // Deep links
    openErrorDetails: 'open_error_details',
    errorType: 'error_type',
    alertRuleId: 'alert_rule_id',
    openAlertRules: 'open_alert_rules',
  } as const

  const isApplyingRouteQuery = ref(false)
  const isSyncingRouteQuery = ref(false)

  // Fullscreen mode
  const isFullscreen = computed(() => {
    const val = route.query[QUERY_KEYS.fullscreen]
    return val === '1' || val === 'true'
  })

  function exitFullscreen() {
    const nextQuery = { ...route.query }
    delete nextQuery[QUERY_KEYS.fullscreen]
    router.replace({ query: nextQuery })
  }

  function enterFullscreen() {
    const nextQuery = { ...route.query, [QUERY_KEYS.fullscreen]: '1' }
    router.replace({ query: nextQuery })
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && isFullscreen.value) {
      exitFullscreen()
    }
  }

  let dashboardFetchController: AbortController | null = null
  let dashboardFetchSeq = 0

  function isCanceledRequest(err: unknown): boolean {
    return (
      !!err &&
      typeof err === 'object' &&
      'code' in err &&
      (err as Record<string, unknown>).code === 'ERR_CANCELED'
    )
  }

  function abortDashboardFetch() {
    if (dashboardFetchController) {
      dashboardFetchController.abort()
      dashboardFetchController = null
    }
  }

  const readQueryString = (key: string): string => {
    const value = route.query[key]
    if (typeof value === 'string') return value
    if (Array.isArray(value) && typeof value[0] === 'string') return value[0]
    return ''
  }

  const applyRouteQueryToState = () => {
    const nextTab = readQueryString(QUERY_KEYS.tab)
    activeTab.value = allowedModuleTabs.has(nextTab as OpsModuleTab) ? (nextTab as OpsModuleTab) : 'overview'

    const nextTimeRange = readQueryString(QUERY_KEYS.timeRange)
    if (nextTimeRange && allowedTimeRanges.has(nextTimeRange as TimeRange)) {
      timeRange.value = nextTimeRange as TimeRange
    }

    platform.value = readQueryString(QUERY_KEYS.platform) || ''

    groupId.value = readQueryString(QUERY_KEYS.groupId) || null

    const nextMode = readQueryString(QUERY_KEYS.queryMode)
    if (nextMode && allowedQueryModes.has(nextMode as QueryMode)) {
      queryMode.value = nextMode as QueryMode
    } else {
      const fallback = adminSettingsStore.opsQueryModeDefault || 'auto'
      queryMode.value = allowedQueryModes.has(fallback as QueryMode) ? (fallback as QueryMode) : 'auto'
    }

    // Deep links
    const openRules = readQueryString(QUERY_KEYS.openAlertRules)
    if (openRules === '1' || openRules === 'true') {
      activeTab.value = 'alerts'
    }

    const ruleID = readQueryString(QUERY_KEYS.alertRuleId)
    if (ruleID) {
      activeTab.value = 'alerts'
    }

    const openErr = readQueryString(QUERY_KEYS.openErrorDetails)
    if (openErr === '1' || openErr === 'true') {
      const typ = readQueryString(QUERY_KEYS.errorType)
      errorDetailsType.value = typ === 'upstream' ? 'upstream' : 'request'
      showErrorDetails.value = true
    }
  }

  const buildQueryFromState = () => {
    const next: Record<string, any> = { ...route.query }

    Object.values(QUERY_KEYS).forEach((k) => {
      delete next[k]
    })

    if (timeRange.value !== '1h') next[QUERY_KEYS.timeRange] = timeRange.value
    if (platform.value) next[QUERY_KEYS.platform] = platform.value
    if (groupId.value) next[QUERY_KEYS.groupId] = groupId.value
    if (queryMode.value !== 'auto') next[QUERY_KEYS.queryMode] = queryMode.value
    if (activeTab.value !== 'overview') next[QUERY_KEYS.tab] = activeTab.value

    return next
  }

  const syncQueryToRoute = useDebounceFn(async () => {
    if (isApplyingRouteQuery.value) return
    const nextQuery = buildQueryFromState()

    const curr = route.query as Record<string, any>
    const nextKeys = Object.keys(nextQuery)
    const currKeys = Object.keys(curr)
    const sameLength = nextKeys.length === currKeys.length
    const sameValues =
      sameLength && nextKeys.every((k) => String(curr[k] ?? '') === String(nextQuery[k] ?? ''))
    if (sameValues) return

    try {
      isSyncingRouteQuery.value = true
      await router.replace({ query: nextQuery })
    } finally {
      isSyncingRouteQuery.value = false
    }
  }, 250)

  const overview = ref<OpsDashboardOverview | null>(null)
  const metricThresholds = ref<OpsMetricThresholds | null>(null)

  const throughputTrend = ref<OpsThroughputTrendResponse | null>(null)
  const loadingTrend = ref(false)

  const switchTrend = ref<OpsThroughputTrendResponse | null>(null)
  const loadingSwitchTrend = ref(false)

  const latencyHistogram = ref<OpsLatencyHistogramResponse | null>(null)
  const loadingLatency = ref(false)

  const errorTrend = ref<OpsErrorTrendResponse | null>(null)
  const loadingErrorTrend = ref(false)

  const errorDistribution = ref<OpsErrorDistributionResponse | null>(null)
  const loadingErrorDistribution = ref(false)

  const selectedErrorId = ref<string | null>(null)
  const showErrorModal = ref(false)

  const showErrorDetails = ref(false)
  const errorDetailsType = ref<'request' | 'upstream'>('request')

  const showRequestDetails = ref(false)
  const requestDetailsPreset = ref<OpsRequestDetailsPreset>({
    title: '',
    kind: 'all',
    sort: 'created_at_desc',
  })

  const showSettingsDialog = ref(false)

  applyRouteQueryToState()

  // Auto refresh settings
  const showAlertEvents = ref(true)
  const showOpenAITokenStats = ref(false)
  const autoRefreshEnabled = ref(false)
  const autoRefreshIntervalMs = ref(30000) // default 30 seconds
  const autoRefreshCountdown = ref(0)

  // Used to trigger child component refreshes in a single shared cadence.
  const dashboardRefreshToken = ref(0)

  // Countdown timer (drives auto refresh; updates every second)
  const { pause: pauseCountdown, resume: resumeCountdown } = useIntervalFn(
    () => {
      if (!autoRefreshEnabled.value) return
      if (!opsEnabled.value) return
      if (loading.value) return

      if (autoRefreshCountdown.value <= 0) {
        // Fetch immediately when the countdown reaches 0.
        // fetchData() will reset the countdown to the full interval.
        fetchData()
        return
      }

      autoRefreshCountdown.value -= 1
    },
    1000,
    { immediate: false },
  )

  // Load ops dashboard presentation settings from backend.
  async function loadDashboardAdvancedSettings() {
    try {
      const settings = await opsAPI.getAdvancedSettings()
      showAlertEvents.value = settings.display_alert_events
      showOpenAITokenStats.value = settings.display_openai_token_stats
      autoRefreshEnabled.value = settings.auto_refresh_enabled
      autoRefreshIntervalMs.value = settings.auto_refresh_interval_seconds * 1000
      autoRefreshCountdown.value = settings.auto_refresh_interval_seconds
    } catch (err) {
      console.error('[OpsDashboard] Failed to load dashboard advanced settings', err)
      showAlertEvents.value = true
      showOpenAITokenStats.value = false
      autoRefreshEnabled.value = false
      autoRefreshIntervalMs.value = 30000
      autoRefreshCountdown.value = 0
    }
  }

  function handleThroughputSelectPlatform(nextPlatform: string) {
    platform.value = nextPlatform || ''
    groupId.value = null
  }

  function handleThroughputSelectGroup(nextGroupId: string) {
    groupId.value = nextGroupId || null
  }

  function handleOpenRequestDetails(preset?: OpsRequestDetailsPreset) {
    const basePreset: OpsRequestDetailsPreset = {
      title: t('admin.ops.requestDetails.title'),
      kind: 'all',
      sort: 'created_at_desc',
    }

    requestDetailsPreset.value = { ...basePreset, ...(preset ?? {}) }
    if (!requestDetailsPreset.value.title) requestDetailsPreset.value.title = basePreset.title
    // Ensure only one modal visible at a time.
    showErrorDetails.value = false
    showErrorModal.value = false
    showRequestDetails.value = true
  }

  function openErrorDetails(kind: 'request' | 'upstream') {
    errorDetailsType.value = kind
    // Ensure only one modal visible at a time.
    showRequestDetails.value = false
    showErrorModal.value = false
    showErrorDetails.value = true
  }

  function onTimeRangeChange(v: string | number | boolean | null) {
    if (typeof v !== 'string') return
    if (!allowedTimeRanges.has(v as TimeRange)) return
    timeRange.value = v as TimeRange
  }

  function onCustomTimeRangeChange(startTime: string, endTime: string) {
    customStartTime.value = startTime
    customEndTime.value = endTime
  }

  async function onSettingsSaved() {
    await loadDashboardAdvancedSettings()
    loadThresholds()
    fetchData()
  }

  function onPlatformChange(v: string | number | boolean | null) {
    platform.value = typeof v === 'string' ? v : ''
  }

  function onGroupChange(v: string | number | boolean | null) {
    groupId.value = typeof v === 'string' && v ? v : null
  }

  function onQueryModeChange(v: string | number | boolean | null) {
    if (typeof v !== 'string') return
    if (!allowedQueryModes.has(v as QueryMode)) return
    queryMode.value = v as QueryMode
  }

  function openError(id: string) {
    selectedErrorId.value = id
    // Ensure only one modal visible at a time.
    showErrorDetails.value = false
    showRequestDetails.value = false
    showErrorModal.value = true
  }

  function buildApiParams() {
    const params: any = {
      platform: platform.value || undefined,
      group_id: groupId.value ?? undefined,
      mode: queryMode.value,
    }

    if (timeRange.value === 'custom') {
      if (customStartTime.value && customEndTime.value) {
        params.start_time = customStartTime.value
        params.end_time = customEndTime.value
      } else {
        // Safety fallback: avoid sending time_range=custom (backend may not support it)
        params.time_range = '1h'
      }
    } else {
      params.time_range = timeRange.value
    }

    return params
  }

  function buildSwitchTrendParams() {
    const params: any = {
      platform: platform.value || undefined,
      group_id: groupId.value ?? undefined,
      mode: queryMode.value,
    }
    const endTime = new Date()
    const startTime = new Date(endTime.getTime() - switchTrendWindowMs)
    params.start_time = startTime.toISOString()
    params.end_time = endTime.toISOString()
    return params
  }

  async function refreshOverviewWithCancel(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    try {
      const data = await opsAPI.getDashboardOverview(buildApiParams(), { signal })
      if (fetchSeq !== dashboardFetchSeq) return
      overview.value = data
    } catch (err: any) {
      if (fetchSeq !== dashboardFetchSeq || isCanceledRequest(err)) return
      overview.value = null
      appStore.showError(err?.message || t('admin.ops.failedToLoadOverview'))
    }
  }

  async function refreshSwitchTrendWithCancel(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    loadingSwitchTrend.value = true
    try {
      const data = await opsAPI.getThroughputTrend(buildSwitchTrendParams(), { signal })
      if (fetchSeq !== dashboardFetchSeq) return
      switchTrend.value = data
    } catch (err: any) {
      if (fetchSeq !== dashboardFetchSeq || isCanceledRequest(err)) return
      switchTrend.value = null
      appStore.showError(err?.message || t('admin.ops.failedToLoadSwitchTrend'))
    } finally {
      if (fetchSeq === dashboardFetchSeq) {
        loadingSwitchTrend.value = false
      }
    }
  }

  async function refreshThroughputTrendWithCancel(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    loadingTrend.value = true
    try {
      const data = await opsAPI.getThroughputTrend(buildApiParams(), { signal })
      if (fetchSeq !== dashboardFetchSeq) return
      throughputTrend.value = data
    } catch (err: any) {
      if (fetchSeq !== dashboardFetchSeq || isCanceledRequest(err)) return
      throughputTrend.value = null
      appStore.showError(err?.message || t('admin.ops.failedToLoadThroughputTrend'))
    } finally {
      if (fetchSeq === dashboardFetchSeq) {
        loadingTrend.value = false
      }
    }
  }

  async function refreshCoreSnapshotWithCancel(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    loadingTrend.value = true
    loadingErrorTrend.value = true
    try {
      const data = await opsAPI.getDashboardSnapshotV2(buildApiParams(), { signal })
      if (fetchSeq !== dashboardFetchSeq) return
      overview.value = data.overview
      throughputTrend.value = data.throughput_trend
      errorTrend.value = data.error_trend
    } catch (err: any) {
      if (fetchSeq !== dashboardFetchSeq || isCanceledRequest(err)) return
      // Fallback to legacy split endpoints when snapshot endpoint is unavailable.
      await Promise.all([
        refreshOverviewWithCancel(fetchSeq, signal),
        refreshThroughputTrendWithCancel(fetchSeq, signal),
        refreshErrorTrendWithCancel(fetchSeq, signal),
      ])
    } finally {
      if (fetchSeq === dashboardFetchSeq) {
        loadingTrend.value = false
        loadingErrorTrend.value = false
      }
    }
  }

  async function refreshLatencyHistogramWithCancel(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    loadingLatency.value = true
    try {
      const data = await opsAPI.getLatencyHistogram(buildApiParams(), { signal })
      if (fetchSeq !== dashboardFetchSeq) return
      latencyHistogram.value = data
    } catch (err: any) {
      if (fetchSeq !== dashboardFetchSeq || isCanceledRequest(err)) return
      latencyHistogram.value = null
      appStore.showError(err?.message || t('admin.ops.failedToLoadLatencyHistogram'))
    } finally {
      if (fetchSeq === dashboardFetchSeq) {
        loadingLatency.value = false
      }
    }
  }

  async function refreshErrorTrendWithCancel(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    loadingErrorTrend.value = true
    try {
      const data = await opsAPI.getErrorTrend(buildApiParams(), { signal })
      if (fetchSeq !== dashboardFetchSeq) return
      errorTrend.value = data
    } catch (err: any) {
      if (fetchSeq !== dashboardFetchSeq || isCanceledRequest(err)) return
      errorTrend.value = null
      appStore.showError(err?.message || t('admin.ops.failedToLoadErrorTrend'))
    } finally {
      if (fetchSeq === dashboardFetchSeq) {
        loadingErrorTrend.value = false
      }
    }
  }

  async function refreshErrorDistributionWithCancel(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    loadingErrorDistribution.value = true
    try {
      const data = await opsAPI.getErrorDistribution(buildApiParams(), { signal })
      if (fetchSeq !== dashboardFetchSeq) return
      errorDistribution.value = data
    } catch (err: any) {
      if (fetchSeq !== dashboardFetchSeq || isCanceledRequest(err)) return
      errorDistribution.value = null
      appStore.showError(err?.message || t('admin.ops.failedToLoadErrorDistribution'))
    } finally {
      if (fetchSeq === dashboardFetchSeq) {
        loadingErrorDistribution.value = false
      }
    }
  }

  async function refreshDeferredPanels(fetchSeq: number, signal: AbortSignal) {
    if (!opsEnabled.value) return
    await Promise.all([
      refreshLatencyHistogramWithCancel(fetchSeq, signal),
      refreshErrorDistributionWithCancel(fetchSeq, signal),
    ])
  }

  function isOpsDisabledError(err: unknown): boolean {
    return (
      !!err &&
      typeof err === 'object' &&
      'code' in err &&
      typeof (err as Record<string, unknown>).code === 'string' &&
      (err as Record<string, unknown>).code === 'OPS_DISABLED'
    )
  }

  async function fetchData() {
    if (!opsEnabled.value) return

    abortDashboardFetch()
    dashboardFetchSeq += 1
    const fetchSeq = dashboardFetchSeq
    dashboardFetchController = new AbortController()

    loading.value = true
    errorMessage.value = ''
    try {
      await Promise.all([
        refreshCoreSnapshotWithCancel(fetchSeq, dashboardFetchController.signal),
        refreshSwitchTrendWithCancel(fetchSeq, dashboardFetchController.signal),
      ])
      if (fetchSeq !== dashboardFetchSeq) return

      lastUpdated.value = new Date()

      // Trigger child component refreshes using the same cadence as the header.
      dashboardRefreshToken.value += 1

      // Reset auto refresh countdown after successful fetch
      if (autoRefreshEnabled.value) {
        autoRefreshCountdown.value = Math.floor(autoRefreshIntervalMs.value / 1000)
      }

      // Defer non-core visual panels to reduce initial blocking.
      void refreshDeferredPanels(fetchSeq, dashboardFetchController.signal)
    } catch (err) {
      if (!isOpsDisabledError(err)) {
        console.error('[ops] failed to fetch dashboard data', err)
        errorMessage.value = t('admin.ops.failedToLoadData')
      }
    } finally {
      if (fetchSeq === dashboardFetchSeq) {
        loading.value = false
        hasLoadedOnce.value = true
      }
    }
  }

  watch(
    () => [timeRange.value, platform.value, groupId.value, queryMode.value] as const,
    () => {
      if (isApplyingRouteQuery.value) return
      if (opsEnabled.value) {
        fetchData()
      }
      syncQueryToRoute()
    },
  )

  watch(
    () => route.query,
    () => {
      if (isSyncingRouteQuery.value) return

      const prevTimeRange = timeRange.value
      const prevPlatform = platform.value
      const prevGroupId = groupId.value

      isApplyingRouteQuery.value = true
      applyRouteQueryToState()
      isApplyingRouteQuery.value = false

      const changed =
        prevTimeRange !== timeRange.value || prevPlatform !== platform.value || prevGroupId !== groupId.value
      if (changed) {
        if (opsEnabled.value) {
          fetchData()
        }
      }
    },
  )

  onMounted(async () => {
    // Fullscreen mode: listen for ESC key
    window.addEventListener('keydown', handleKeydown)

    await adminSettingsStore.fetch()
    if (!adminSettingsStore.opsMonitoringEnabled) {
      await router.replace('/admin/settings')
      return
    }

    loadThresholds()
    const settingsPromise = loadDashboardAdvancedSettings()
    if (opsEnabled.value) {
      void fetchData()
    }
    await settingsPromise

    // Start auto refresh if enabled
    if (autoRefreshEnabled.value) {
      resumeCountdown()
    }
  })

  async function loadThresholds() {
    try {
      const thresholds = await opsAPI.getMetricThresholds()
      metricThresholds.value = thresholds || null
    } catch (err) {
      console.warn('[OpsDashboard] Failed to load thresholds', err)
      metricThresholds.value = null
    }
  }

  onUnmounted(() => {
    window.removeEventListener('keydown', handleKeydown)
    abortDashboardFetch()
    pauseCountdown()
  })

  // Watch auto refresh settings changes
  watch(autoRefreshEnabled, (enabled) => {
    if (enabled) {
      autoRefreshCountdown.value = Math.floor(autoRefreshIntervalMs.value / 1000)
      resumeCountdown()
    } else {
      pauseCountdown()
      autoRefreshCountdown.value = 0
    }
  })

  // Reload auto refresh settings after settings dialog is closed
  watch(showSettingsDialog, async (show) => {
    if (!show) {
      await loadDashboardAdvancedSettings()
    }
  })

  const $ = ui.bindings({
    isFullscreen,
    AppLayout,
    errorMessage,
    t,
    moduleTabs,
    activeTab,
    selectTab,
    loading,
    hasLoadedOnce,
    overview,
    platform,
    groupId,
    timeRange,
    queryMode,
    lastUpdated,
    metricThresholds,
    autoRefreshEnabled,
    autoRefreshCountdown,
    customStartTime,
    customEndTime,
    onTimeRangeChange,
    onPlatformChange,
    onGroupChange,
    onQueryModeChange,
    onCustomTimeRangeChange,
    fetchData,
    handleOpenRequestDetails,
    openErrorDetails,
    showSettingsDialog,
    enterFullscreen,
    exitFullscreen,
    opsEnabled,
    dashboardRefreshToken,
    switchTrend,
    loadingSwitchTrend,
    switchTrendTimeRange,
    throughputTrend,
    loadingTrend,
    handleThroughputSelectPlatform,
    handleThroughputSelectGroup,
    latencyHistogram,
    loadingLatency,
    errorDistribution,
    loadingErrorDistribution,
    errorTrend,
    loadingErrorTrend,
    showOpenAITokenStats,
    showAlertEvents,
    onSettingsSaved,
    showErrorDetails,
    errorDetailsType,
    openError,
    selectedErrorId,
    showErrorModal,
    requestDetailsPreset,
    showRequestDetails,
  })
  return () => (
    <ui.Dynamic
      {...ui.props({
        'data-s-adc74a366': '',
        is: $.isFullscreen ? 'div' : $.AppLayout,
        className: $.isFullscreen ? 'views-admin-ops-ops-dashboard__component' : '',
      })}
    >
      {
        <AdminPageLayout table={false} className={$.isFullscreen ? 'views-admin-ops-ops-dashboard__panel-9 pb-4' : 'pb-4'}>
          {$.errorMessage ? (
            <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel">
              {ui.text($.errorMessage)}
            </div>
          ) : null}
          {$.loading && !$.hasLoadedOnce ? (
            <OpsDashboardSkeleton {...ui.props({ 'data-s-adc74a366': '', fullscreen: $.isFullscreen })} />
          ) : $.opsEnabled ? (
            <OpsDashboardHeader
              {...ui.props({
                'data-s-adc74a366': '',
                slots: {
                  tabs: () => (
                    <nav
                      {...ui.dom({
                        'data-s-adc74a366': '',
                        className: 'admin-row',
                        role: 'tablist',
                        'aria-label': $.t('admin.ops.moduleTabs.ariaLabel'),
                      })}
                    >
                      {
                        <div className="flex flex-wrap gap-2">
                          {ui.list($.moduleTabs, (tab) => (
                            <LiquidButton variant="ghost"
                              key={tab.value}
                              {...ui.dom({
                                'data-s-adc74a366': '',
                                type: 'button',
                                role: 'tab',
                                'aria-selected': $.activeTab === tab.value,
                                className: [
                                  'views-admin-ops-ops-dashboard__action',
                                  $.activeTab === tab.value
                                    ? 'views-admin-ops-ops-dashboard__action-2'
                                    : 'views-admin-ops-ops-dashboard__action-3',
                                ],
                                onClick: () => {
                                  $.selectTab(tab.value)
                                },
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-adc74a366': '', name: tab.icon, size: 'sm' })} />}{' '}
                              {ui.text(tab.label)}
                            </LiquidButton>
                          ))}
                        </div>
                      }
                    </nav>
                  ),
                },
                overview: $.overview,
                platform: $.platform,
                groupId: $.groupId,
                timeRange: $.timeRange,
                queryMode: $.queryMode,
                loading: $.loading,
                lastUpdated: $.lastUpdated,
                thresholds: $.metricThresholds,
                autoRefreshEnabled: $.autoRefreshEnabled,
                autoRefreshCountdown: $.autoRefreshCountdown,
                fullscreen: $.isFullscreen,
                compact: !$.isFullscreen && $.activeTab !== 'overview',
                customStartTime: $.customStartTime,
                customEndTime: $.customEndTime,
                onUpdateTimeRange: $.onTimeRangeChange,
                onUpdatePlatform: $.onPlatformChange,
                onUpdateGroup: $.onGroupChange,
                onUpdateQueryMode: $.onQueryModeChange,
                onUpdateCustomTimeRange: $.onCustomTimeRangeChange,
                onRefresh: $.fetchData,
                onOpenRequestDetails: $.handleOpenRequestDetails,
                onOpenErrorDetails: $.openErrorDetails,
                onOpenSettings: () => {
                  $.showSettingsDialog = true
                },
                onOpenAlertRules: () => {
                  $.selectTab('alerts')
                },
                onEnterFullscreen: $.enterFullscreen,
                onExitFullscreen: $.exitFullscreen,
              })}
            />
          ) : null}
          {$.opsEnabled && !($.loading && !$.hasLoadedOnce) ? (
            <>
              {$.activeTab === 'overview' || $.isFullscreen ? (
                <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel-3">
                  {
                    <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel-4">
                      {
                        <OpsConcurrencyCard
                          {...ui.props({
                            'data-s-adc74a366': '',
                            platformFilter: $.platform,
                            groupIdFilter: $.groupId,
                            refreshToken: $.dashboardRefreshToken,
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel-5">
                      {
                        <OpsSwitchRateTrendChart
                          {...ui.props({
                            'data-s-adc74a366': '',
                            points: $.switchTrend?.points ?? [],
                            loading: $.loadingSwitchTrend,
                            timeRange: $.switchTrendTimeRange,
                            fullscreen: $.isFullscreen,
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel-6">
                      {
                        <OpsThroughputTrendChart
                          {...ui.props({
                            'data-s-adc74a366': '',
                            points: $.throughputTrend?.points ?? [],
                            byPlatform: $.throughputTrend?.by_platform ?? [],
                            topGroups: $.throughputTrend?.top_groups ?? [],
                            loading: $.loadingTrend,
                            timeRange: $.timeRange,
                            fullscreen: $.isFullscreen,
                            onSelectPlatform: $.handleThroughputSelectPlatform,
                            onSelectGroup: $.handleThroughputSelectGroup,
                            onOpenDetails: $.handleOpenRequestDetails,
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.activeTab === 'analysis' && !$.isFullscreen ? (
                <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel-7">
                  {
                    <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel-8">
                      {
                        <OpsLatencyChart
                          {...ui.props({
                            'data-s-adc74a366': '',
                            latencyData: $.latencyHistogram,
                            loading: $.loadingLatency,
                          })}
                        />
                      }
                      {
                        <OpsErrorDistributionChart
                          {...ui.props({
                            'data-s-adc74a366': '',
                            data: $.errorDistribution,
                            loading: $.loadingErrorDistribution,
                            onOpenDetails: () => {
                              $.openErrorDetails('request')
                            },
                          })}
                        />
                      }
                      {
                        <OpsErrorTrendChart
                          {...ui.props({
                            'data-s-adc74a366': '',
                            points: $.errorTrend?.points ?? [],
                            loading: $.loadingErrorTrend,
                            timeRange: $.timeRange,
                            onOpenRequestErrors: () => {
                              $.openErrorDetails('request')
                            },
                            onOpenUpstreamErrors: () => {
                              $.openErrorDetails('upstream')
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {$.showOpenAITokenStats ? (
                    <OpsOpenAITokenStatsCard
                      {...ui.props({
                        'data-s-adc74a366': '',
                        platformFilter: $.platform,
                        groupIdFilter: $.groupId,
                        refreshToken: $.dashboardRefreshToken,
                      })}
                    />
                  ) : null}
                </div>
              ) : null}
              {$.activeTab === 'alerts' && !$.isFullscreen ? (
                <div data-s-adc74a366="" className="views-admin-ops-ops-dashboard__panel-7">
                  {$.showAlertEvents ? (
                    <OpsAlertEventsCard {...ui.props({ 'data-s-adc74a366': '' })} />
                  ) : null}
                  {<OpsAlertRulesCard {...ui.props({ 'data-s-adc74a366': '' })} />}
                </div>
              ) : null}
              {$.activeTab === 'logs' && !$.isFullscreen ? (
                <OpsSystemLogTable
                  {...ui.props({
                    'data-s-adc74a366': '',
                    platformFilter: $.platform,
                    refreshToken: $.dashboardRefreshToken,
                  })}
                />
              ) : null}
            </>
          ) : null}
          {!$.isFullscreen ? (
            <>
              {
                <OpsSettingsDialog
                  {...ui.props({
                    'data-s-adc74a366': '',
                    show: $.showSettingsDialog,
                    onClose: () => {
                      $.showSettingsDialog = false
                    },
                    onSaved: $.onSettingsSaved,
                  })}
                />
              }
              {
                <OpsErrorDetailsModal
                  {...ui.props({
                    'data-s-adc74a366': '',
                    show: $.showErrorDetails,
                    timeRange: $.timeRange,
                    customStartTime: $.customStartTime,
                    customEndTime: $.customEndTime,
                    platform: $.platform,
                    groupId: $.groupId,
                    errorType: $.errorDetailsType,
                    onUpdateShow: ($event: any) => {
                      $.showErrorDetails = $event
                    },
                    onOpenErrorDetail: $.openError,
                  })}
                />
              }
              {
                <OpsErrorDetailModal
                  {...ui.props({
                    'data-s-adc74a366': '',
                    errorId: $.selectedErrorId,
                    errorType: $.errorDetailsType,
                    show: $.showErrorModal,
                    onUpdateShow: ($next: any) => {
                      $.showErrorModal = $next
                    },
                  })}
                />
              }
              {
                <OpsRequestDetailsModal
                  {...ui.props({
                    'data-s-adc74a366': '',
                    timeRange: $.timeRange,
                    preset: $.requestDetailsPreset,
                    platform: $.platform,
                    groupId: $.groupId,
                    onOpenErrorDetail: $.openError,
                    modelValue: $.showRequestDetails,
                    onUpdateModelValue: ($next: any) => {
                      $.showRequestDetails = $next
                    },
                  })}
                />
              }
            </>
          ) : null}
        </AdminPageLayout>
      }
    </ui.Dynamic>
  )
})
