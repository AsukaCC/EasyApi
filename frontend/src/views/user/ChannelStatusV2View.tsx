import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { usePageLoading } from '@/composables/usePageLoading'
import { useI18n } from '@/i18n'
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@/ui/state'
import { useRoute, useRouter } from '@/router/navigation'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import FilterMultiSelect from '@/features/channel-monitor-v2/FilterMultiSelect'
import MetricCell from '@/features/channel-monitor-v2/MetricCell'
import MonitorRankBadge from '@/features/channel-monitor-v2/MonitorRankBadge'
import MonitorTrendChart from '@/features/channel-monitor-v2/MonitorTrendChart'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { isChannelMonitorThroughputHidden, isChannelMonitorUserRankingHidden } from '@/utils/featureFlags'
import * as api from '@/api/channelMonitorV2'
import type {
  HealthState,
  MonitorDimensions,
  MonitorErrorRow,
  MonitorFilter,
  MonitorHealth,
  MonitorModelRow,
  MonitorRange,
  MonitorSnapshot,
  MonitorUserRow,
} from '@/api/channelMonitorV2'
import {
  errorRateClass,
  formatLatencyKpiSecondary,
  formatLatencyPrivacy,
  formatMonitorMs,
  formatMonitorPercent,
  formatMonitorThroughput,
  formatMonitorTokensPerSecond,
  tokensPerSecondFromTpm,
  healthScoreClass,
  monitorErrorCategoryLabel,
  ttftDisplayState,
} from '@/features/channel-monitor-v2/monitorFormat'
import './ChannelStatusV2View.css'

import * as ui from '@/ui/view'

export default ui.view('ChannelStatusV2View', [], [], [], (_ctx) => {
  type Tab = 'models' | 'errors' | 'users'

  const route = useRoute()
  const router = useRouter()
  const authStore = useAuthStore()
  const appStore = useAppStore()
  const { t, te, locale } = useI18n()
  const isAdmin = computed(() => authStore.isAdmin)
  /** Admins always see RPM/TPM; users honor the hide-throughput system setting. */
  const showThroughput = computed(() => isAdmin.value || !isChannelMonitorThroughputHidden())
  /** Admins always see ranking; users honor the hide-user-ranking system setting. */
  const showUserRanking = computed(() => isAdmin.value || !isChannelMonitorUserRankingHidden())

  const ranges = computed(() => [
    { value: '90m' as MonitorRange, label: t('channelMonitorV2.ranges.90m') },
    { value: '24h' as MonitorRange, label: t('channelMonitorV2.ranges.24h') },
    { value: '7d' as MonitorRange, label: t('channelMonitorV2.ranges.7d') },
    { value: '14d' as MonitorRange, label: t('channelMonitorV2.ranges.14d') },
    { value: '30d' as MonitorRange, label: t('channelMonitorV2.ranges.30d') },
  ])
  const tabs = computed(() => {
    const items: Array<{ value: Tab; label: string }> = [
      { value: 'models', label: t('channelMonitorV2.tabs.models') },
      { value: 'errors', label: t('channelMonitorV2.tabs.errors') },
    ]
    if (showUserRanking.value) {
      items.push({ value: 'users', label: t('channelMonitorV2.tabs.users') })
    }
    return items
  })
  const filter = ref<MonitorFilter>({
    range: parseRange(route.query.range),
    platforms: csv(route.query.platform),
    groupIds: csv(route.query.group),
    models: csv(route.query.model),
  })
  const activeTab = ref<Tab>(parseTab(route.query.tab, showUserRanking.value))
  const dimensions = ref<MonitorDimensions>({ platforms: [], groups: [], models: [] })
  const snapshot = ref<MonitorSnapshot | null>(null)
  const modelRows = ref<MonitorModelRow[]>([])
  const errorRows = ref<MonitorErrorRow[]>([])
  const userRows = ref<MonitorUserRow[]>([])
  const loading = ref(false)
  usePageLoading(loading)
  const tabLoading = ref(false)
  const refreshing = ref(false)
  const expandedErrors = ref(new Set<string>())
  let controller: AbortController | null = null
  let sequence = 0
  let autoRefreshTimer: number | null = null

  const hasDimensionFilter = computed(
    () => filter.value.platforms.length + filter.value.groupIds.length + filter.value.models.length > 0,
  )
  // Full platform catalog (never pruned). Groups/models cascade by selected platforms
  // so choosing a platform narrows the other pickers without collapsing platforms.
  const platformOptions = computed(() =>
    (dimensions.value.platforms || []).map((item) => ({
      value: item.value,
      label: item.label,
    })),
  )
  const selectedPlatforms = computed(() => new Set(filter.value.platforms))
  const groupOptions = computed(() =>
    (dimensions.value.groups || [])
      .filter(
        (item) =>
          selectedPlatforms.value.size === 0 || !item.platform || selectedPlatforms.value.has(item.platform),
      )
      .map((item) => ({
        value: String(item.id),
        label: item.platform
          ? `${item.platform} / ${item.name || `#${item.id}`}`
          : item.name || `#${item.id}`,
      })),
  )
  const modelOptions = computed(() =>
    (dimensions.value.models || [])
      .filter(
        (item) =>
          selectedPlatforms.value.size === 0 || !item.platform || selectedPlatforms.value.has(item.platform),
      )
      .map((item) => ({
        value: item.value,
        label:
          item.platform && !item.label.includes(item.platform)
            ? `${item.platform} / ${item.label}`
            : item.label,
      })),
  )
  const selectedGroupIds = computed({
    get: () => filter.value.groupIds,
    set: (value: string[]) => {
      filter.value.groupIds = value.filter(Boolean)
    },
  })
  // Soft-prune group/model selections that fall outside the platform cascade.
  // Do NOT wipe when options are temporarily empty (loading); only drop invalid ids.
  watch(
    [groupOptions, modelOptions],
    () => {
      if (groupOptions.value.length > 0) {
        const allowed = new Set(groupOptions.value.map((item) => item.value))
        const next = filter.value.groupIds.filter((id) => allowed.has(id))
        if (next.length !== filter.value.groupIds.length) {
          filter.value.groupIds = next
        }
      }
      if (modelOptions.value.length > 0) {
        const allowed = new Set(modelOptions.value.map((item) => item.value))
        const next = filter.value.models.filter((model) => allowed.has(model))
        if (next.length !== filter.value.models.length) {
          filter.value.models = next
        }
      }
    },
    { flush: 'post' },
  )
  const activeRowsEmpty = computed(() =>
    activeTab.value === 'models'
      ? modelRows.value.length === 0
      : activeTab.value === 'errors'
        ? errorRows.value.length === 0
        : userRows.value.length === 0,
  )
  /** First-upgrade backfill toward 90m/24h/7d/14d/30d; banner hides when backend omits bootstrap. */
  const bootstrapActive = computed(() => Boolean(snapshot.value?.coverage?.bootstrap?.active))
  const bootstrapPercent = computed(() => {
    const raw = snapshot.value?.coverage?.bootstrap?.progress_percent
    if (typeof raw !== 'number' || Number.isNaN(raw)) return 0
    return Math.min(100, Math.max(0, Math.round(raw)))
  })
  function csv(value: unknown) {
    return typeof value === 'string' ? value.split(',').filter(Boolean) : []
  }
  function parseRange(value: unknown): MonitorRange {
    return ['90m', '24h', '7d', '14d', '30d'].includes(String(value)) ? (value as MonitorRange) : '90m'
  }
  function parseTab(value: unknown, allowUsers: boolean): Tab {
    const allowed: Tab[] = allowUsers ? ['models', 'errors', 'users'] : ['models', 'errors']
    return allowed.includes(value as Tab) ? (value as Tab) : 'models'
  }
  function syncQuery() {
    void router.replace({
      query: {
        range: filter.value.range,
        platform: filter.value.platforms.join(',') || undefined,
        group: filter.value.groupIds.join(',') || undefined,
        model: filter.value.models.join(',') || undefined,
        tab: activeTab.value,
      },
    })
  }
  /** Dimensions catalog: range only — never re-filtered by platform/group/model selection. */
  async function loadDimensions(signal?: AbortSignal, id = sequence) {
    const rangeOnly: MonitorFilter = {
      range: filter.value.range,
      platforms: [],
      groupIds: [],
      models: [],
    }
    const next = await api.getDimensions(rangeOnly, isAdmin.value, signal)
    if (id !== sequence) return
    dimensions.value = next
  }

  async function loadMetrics(signal?: AbortSignal, id = sequence) {
    const [snapshotResult, tabResult] = await Promise.allSettled([
      api.getSnapshot(filter.value, isAdmin.value, signal),
      loadTab(signal, id),
    ])
    if (id !== sequence) return
    if (snapshotResult.status === 'fulfilled') {
      snapshot.value = snapshotResult.value
      scheduleAutoRefresh()
    } else {
      throw snapshotResult.reason
    }
    if (tabResult.status === 'rejected') {
      throw tabResult.reason
    }
  }

  async function reload(silent = true) {
    controller?.abort()
    const request = new AbortController()
    controller = request
    const id = ++sequence
    refreshing.value = true
    if (!silent) loading.value = true
    try {
      // Catalog + metrics in parallel; catalog ignores dimension filters so options never shrink.
      await Promise.all([loadDimensions(request.signal, id), loadMetrics(request.signal, id)])
    } catch (error) {
      if ((error as { name?: string }).name !== 'CanceledError') {
        appStore.showError(extractApiErrorMessage(error, t('channelMonitorV2.loadFailed')))
      }
    } finally {
      if (id === sequence) {
        loading.value = false
        tabLoading.value = false
        refreshing.value = false
      }
    }
  }

  /** When only range changes, still refresh dimensions; dimension filters only re-load metrics. */
  async function reloadMetricsOnly(silent = true) {
    controller?.abort()
    const request = new AbortController()
    controller = request
    const id = ++sequence
    refreshing.value = true
    if (!silent) loading.value = true
    try {
      await loadMetrics(request.signal, id)
    } catch (error) {
      if ((error as { name?: string }).name !== 'CanceledError') {
        appStore.showError(extractApiErrorMessage(error, t('channelMonitorV2.loadFailed')))
      }
    } finally {
      if (id === sequence) {
        loading.value = false
        tabLoading.value = false
        refreshing.value = false
      }
    }
  }
  async function loadTab(signal?: AbortSignal, id = sequence) {
    tabLoading.value = true
    try {
      if (activeTab.value === 'models') {
        modelRows.value = (await api.getModels(filter.value, isAdmin.value, signal)).items || []
      } else if (activeTab.value === 'errors') {
        errorRows.value = (await api.getErrors(filter.value, isAdmin.value, signal)).items || []
      } else if (showUserRanking.value) {
        userRows.value = (await api.getUsers(filter.value, isAdmin.value, signal)).items || []
      } else {
        userRows.value = []
      }
    } catch (error) {
      const e = error as { name?: string; code?: string }
      if (e?.name === 'AbortError' || e?.name === 'CanceledError' || e?.code === 'ERR_CANCELED') return
      appStore.showError(extractApiErrorMessage(error, t('channelMonitorV2.detailLoadFailed')))
    } finally {
      if (id === sequence) tabLoading.value = false
    }
  }
  function setRange(value: MonitorRange) {
    filter.value.range = value
  }
  function clearDimensions() {
    // Replace arrays so deep watch always fires and metrics reload full window.
    filter.value = {
      ...filter.value,
      platforms: [],
      groupIds: [],
      models: [],
    }
  }
  function scheduleAutoRefresh() {
    if (autoRefreshTimer) {
      window.clearInterval(autoRefreshTimer)
      autoRefreshTimer = null
    }
    // Poll faster while first-upgrade bootstrap is filling 90m→30d so the progress bar moves.
    const seconds = bootstrapActive.value ? 10 : snapshot.value?.config?.refresh_interval_seconds || 300
    autoRefreshTimer = window.setInterval(
      () => {
        if (!loading.value && !refreshing.value) {
          void reload(true)
        }
      },
      Math.max(bootstrapActive.value ? 10 : 60, seconds) * 1000,
    )
  }
  function drillModel(row: MonitorModelRow) {
    filter.value.platforms = [row.platform]
    filter.value.models = [row.model]
  }
  function formatRate(value: number) {
    return formatMonitorThroughput(value)
  }
  function exactRate(value: number) {
    return Intl.NumberFormat(locale.value || undefined, { maximumFractionDigits: 2 }).format(value || 0)
  }
  function formatTps(tpm: number | null | undefined) {
    return formatMonitorTokensPerSecond(tpm)
  }
  function exactTps(tpm: number | null | undefined) {
    return Intl.NumberFormat(locale.value || undefined, { maximumFractionDigits: 3 }).format(
      tokensPerSecondFromTpm(tpm),
    )
  }
  function formatPercent(value: number) {
    return formatMonitorPercent(value)
  }
  function formatMs(value: number | null) {
    return formatMonitorMs(value)
  }
  function ttftCellState(
    state: HealthState | undefined,
    metric: { p50_ms: number | null; sample_count?: number },
  ) {
    return ttftDisplayState(state, metric)
  }
  function latencyDetail(metric: {
    p50_ms: number | null
    p90_ms?: number | null
    p95_ms: number | null
    avg_ms?: number | null
  }) {
    return formatLatencyPrivacy(metric.p50_ms, metric.p90_ms, metric.avg_ms, metric.p95_ms)
  }
  /** KPI secondary: AVG · P90 under the P50 primary value. */
  function latencyKpiSecondary(metric: {
    p90_ms?: number | null
    p95_ms: number | null
    avg_ms?: number | null
  }) {
    return formatLatencyKpiSecondary(metric.avg_ms, metric.p90_ms, metric.p95_ms)
  }
  function formatTime(value: string) {
    return formatDateWithOptions(
      new Date(value),
      {
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
      },
      locale.value || undefined,
    )
  }
  function statusDot(health?: MonitorHealth | HealthState, errorRate?: number, requestCount = 0) {
    if (!health || typeof health === 'string') {
      return `status-dot health-${health || 'unknown'}`
    }
    const klass =
      errorRate != null
        ? errorRateClass(errorRate, health, requestCount)
        : health.score != null
          ? healthScoreClass(health, 'overall', 0)
          : `health-${health.overall || 'unknown'}`
    return `status-dot ${klass}`
  }
  function errorLabel(value: string) {
    const key = `channelMonitorV2.errorCategories.${value}`
    return te(key) ? t(key) : monitorErrorCategoryLabel(value)
  }
  function toggleError(category: string) {
    const next = new Set(expandedErrors.value)
    if (next.has(category)) next.delete(category)
    else next.add(category)
    expandedErrors.value = next
  }

  let lastRange: MonitorRange = filter.value.range
  watch(
    filter,
    () => {
      syncQuery()
      const rangeChanged = filter.value.range !== lastRange
      lastRange = filter.value.range
      if (rangeChanged) void reload(true)
      else void reloadMetricsOnly(true)
    },
    { deep: true },
  )
  watch(activeTab, () => {
    syncQuery()
    void loadTab()
  })
  watch(showUserRanking, (allowed) => {
    if (!allowed && activeTab.value === 'users') {
      activeTab.value = 'models'
    }
  })
  onMounted(() => void reload(false))
  onBeforeUnmount(() => {
    controller?.abort()
    if (autoRefreshTimer) window.clearInterval(autoRefreshTimer)
  })

  const $ = ui.bindings({
    t,
    loading,
    refreshing,
    formatTime,
    snapshot,
    bootstrapActive,
    bootstrapPercent,
    reload,
    ranges,
    filter,
    setRange,
    platformOptions,
    groupOptions,
    selectedGroupIds,
    modelOptions,
    hasDimensionFilter,
    clearDimensions,
    showThroughput,
    formatPercent,
    formatMs,
    latencyKpiSecondary,
    latencyDetail,
    ttftCellState,
    formatTps,
    exactTps,
    formatRate,
    exactRate,
    tabs,
    activeTab,
    modelRows,
    drillModel,
    statusDot,
    errorRows,
    toggleError,
    errorLabel,
    expandedErrors,
    isAdmin,
    userRows,
    tabLoading,
    activeRowsEmpty,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-70e2c6782': '' })}>
      {
        <div data-s-70e2c6782="" className="channel-monitor page-shell--wide">
          {
            <section data-s-70e2c6782="" className="channel-monitor-shell card">
              {
                <header data-s-70e2c6782="" className="views-user-channel-status-v2-view__header page-header">
                  {
                    <div data-s-70e2c6782="" className="views-user-channel-status-v2-view__panel-2">
                      {
                        <h1
                          data-s-70e2c6782=""
                          className="views-user-channel-status-v2-view__heading page-title"
                        >
                          {
                            <span data-s-70e2c6782="" className="views-user-channel-status-v2-view__text">
                              {<Icon {...ui.props({ 'data-s-70e2c6782': '', name: 'chart', size: 'sm' })} />}
                            </span>
                          }{' '}
                          {ui.text($.t('channelMonitorV2.title'))}
                        </h1>
                      }
                      {
                        <div
                          data-s-70e2c6782=""
                          className="views-user-channel-status-v2-view__panel-3 page-description"
                        >
                          {
                            <span data-s-70e2c6782="" className="views-user-channel-status-v2-view__text-2">
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-70e2c6782': '',
                                    className: [
                                      'views-user-channel-status-v2-view__text-3',
                                      $.loading || $.refreshing
                                        ? 'views-user-channel-status-v2-view__text-21'
                                        : 'views-user-channel-status-v2-view__text-22',
                                    ],
                                  })}
                                />
                              }
                            </span>
                          }
                          {$.refreshing ? (
                            <span data-s-70e2c6782="" className="views-user-channel-status-v2-view__text-4">
                              {<LoadingSpinner {...ui.props({ 'data-s-70e2c6782': '', size: 'sm' })} />}{' '}
                              {ui.text($.t('channelMonitorV2.updating'))}
                            </span>
                          ) : $.snapshot?.coverage.data_through ? (
                            <span data-s-70e2c6782="">
                              {ui.text(
                                $.t('channelMonitorV2.updatedTo', {
                                  time: $.formatTime($.snapshot.coverage.data_through),
                                }),
                              )}
                            </span>
                          ) : (
                            <span data-s-70e2c6782="" className="views-user-channel-status-v2-view__text-5">
                              {ui.text($.t('common.loading'))}
                            </span>
                          )}
                          {$.snapshot && !$.snapshot.coverage.coverage_complete && !$.bootstrapActive ? (
                            <span data-s-70e2c6782="" className="badge badge-warning">
                              {ui.text($.t('channelMonitorV2.partialCoverage'))}
                            </span>
                          ) : null}
                          {$.bootstrapActive ? (
                            <span
                              data-s-70e2c6782=""
                              className="views-user-channel-status-v2-view__text-6 badge badge-primary"
                            >
                              {<LoadingSpinner {...ui.props({ 'data-s-70e2c6782': '', size: 'sm' })} />}{' '}
                              {ui.text(
                                $.t('channelMonitorV2.bootstrap.progress', {
                                  percent: $.bootstrapPercent,
                                }),
                              )}
                            </span>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-70e2c6782': '',
                        variant: 'outline',
                        className: 'views-user-channel-status-v2-view__action btn btn-secondary btn-icon',
                        type: 'button',
                        title: $.t('common.refresh'),
                        disabled: $.loading,
                        onClick: () => {
                          $.reload(false)
                        },
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-70e2c6782': '',
                            name: 'refresh',
                            size: 'sm',
                            className: $.loading ? 'views-user-channel-status-v2-view__icon' : '',
                          })}
                        />
                      }
                    </LiquidButton>
                  }
                </header>
              }
              {$.bootstrapActive ? (
                <div
                  data-s-70e2c6782=""
                  className="views-user-channel-status-v2-view__panel-4"
                  role="status"
                  aria-live="polite"
                >
                  {
                    <div data-s-70e2c6782="" className="views-user-channel-status-v2-view__panel-5">
                      {
                        <div data-s-70e2c6782="" className="views-user-channel-status-v2-view__panel-6">
                          {
                            <p data-s-70e2c6782="" className="views-user-channel-status-v2-view__description">
                              {ui.text($.t('channelMonitorV2.bootstrap.title'))}
                            </p>
                          }
                          {
                            <p
                              data-s-70e2c6782=""
                              className="views-user-channel-status-v2-view__description-2"
                            >
                              {ui.text($.t('channelMonitorV2.bootstrap.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <span data-s-70e2c6782="" className="views-user-channel-status-v2-view__text-7">
                          {ui.text(
                            $.t('channelMonitorV2.bootstrap.progress', {
                              percent: $.bootstrapPercent,
                            }),
                          )}
                        </span>
                      }
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-70e2c6782': '',
                        className: 'views-user-channel-status-v2-view__panel-7',
                        role: 'progressbar',
                        'aria-valuenow': $.bootstrapPercent,
                        'aria-valuemin': '0',
                        'aria-valuemax': '100',
                        'aria-label': $.t('channelMonitorV2.bootstrap.working'),
                      })}
                    >
                      {
                        <div
                          {...ui.dom({
                            'data-s-70e2c6782': '',
                            className: 'views-user-channel-status-v2-view__panel-8',
                            style: {
                              width: `${$.bootstrapPercent}%`,
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              ) : null}
              {
                <div
                  data-s-70e2c6782=""
                  className="views-user-channel-status-v2-view__panel-9 monitor-toolbar"
                >
                  {
                    <div
                      {...ui.dom({
                        'data-s-70e2c6782': '',
                        className:
                          'views-user-channel-status-v2-view__panel-10 tabs monitor-tabs monitor-range-tabs',
                        role: 'group',
                        'aria-label': $.t('channelMonitorV2.timeRange'),
                      })}
                    >
                      {ui.list($.ranges, (option) => (
                        <LiquidButton
                          key={option.value}
                          {...ui.props({
                            'data-s-70e2c6782': '',
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'views-user-channel-status-v2-view__action-2 tab monitor-tabs__tab',
                              $.filter.range === option.value ? 'tab-active' : '',
                            ],
                            onClick: () => {
                              $.setRange(option.value)
                            },
                          })}
                        >
                          {ui.text(option.label)}
                        </LiquidButton>
                      ))}
                    </div>
                  }
                  {
                    <span
                      data-s-70e2c6782=""
                      className="views-user-channel-status-v2-view__text-8"
                      aria-hidden="true"
                    />
                  }
                  {
                    <FilterMultiSelect
                      {...ui.props({
                        'data-s-70e2c6782': '',
                        compact: true,
                        label: $.t('channelMonitorV2.filters.platform'),
                        allLabel: $.t('channelMonitorV2.filters.allPlatforms'),
                        options: $.platformOptions,
                        modelValue: $.filter.platforms,
                        onUpdateModelValue: ($next: any) => {
                          $.filter.platforms = $next
                        },
                      })}
                    />
                  }
                  {
                    <FilterMultiSelect
                      {...ui.props({
                        'data-s-70e2c6782': '',
                        compact: true,
                        label: $.t('channelMonitorV2.filters.group'),
                        allLabel: $.t('channelMonitorV2.filters.allGroups'),
                        options: $.groupOptions,
                        modelValue: $.selectedGroupIds,
                        onUpdateModelValue: ($next: any) => {
                          $.selectedGroupIds = $next
                        },
                      })}
                    />
                  }
                  {
                    <FilterMultiSelect
                      {...ui.props({
                        'data-s-70e2c6782': '',
                        compact: true,
                        label: $.t('channelMonitorV2.filters.model'),
                        allLabel: $.t('channelMonitorV2.filters.allModels'),
                        options: $.modelOptions,
                        modelValue: $.filter.models,
                        onUpdateModelValue: ($next: any) => {
                          $.filter.models = $next
                        },
                      })}
                    />
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-70e2c6782': '',
                        variant: 'ghost',
                        size: 'sm',
                        type: 'button',
                        className: [
                          'views-user-channel-status-v2-view__action-3 btn btn-ghost btn-sm',
                          !$.hasDimensionFilter ? 'views-user-channel-status-v2-view__action-7' : '',
                        ],
                        disabled: !$.hasDimensionFilter,
                        onClick: $.clearDimensions,
                      })}
                    >
                      {ui.text($.t('channelMonitorV2.clearFilters'))}
                    </LiquidButton>
                  }
                </div>
              }
            </section>
          }
          {$.snapshot ? (
            <section
              {...ui.dom({
                'data-s-70e2c6782': '',
                className: [
                  'views-user-channel-status-v2-view__section-2',
                  $.showThroughput
                    ? 'views-user-channel-status-v2-view__section-4'
                    : 'views-user-channel-status-v2-view__section-5',
                ],
                'aria-label': $.t('channelMonitorV2.summaryAria'),
              })}
            >
              {
                <MetricCell
                  {...ui.props({
                    'data-s-70e2c6782': '',
                    label: $.t('channelMonitorV2.metrics.successRate'),
                    value: $.formatPercent(1 - $.snapshot.metrics.error_rate),
                    detail: $.t('channelMonitorV2.metrics.errorRateValue', {
                      value: $.formatPercent($.snapshot.metrics.error_rate),
                    }),
                    state: $.snapshot.health.error_rate,
                  })}
                />
              }
              {
                <MetricCell
                  {...ui.props({
                    'data-s-70e2c6782': '',
                    label: $.t('channelMonitorV2.metrics.ttftP50'),
                    value: $.formatMs($.snapshot.metrics.ttft.p50_ms),
                    detail: $.latencyKpiSecondary($.snapshot.metrics.ttft),
                    title: $.latencyDetail($.snapshot.metrics.ttft),
                    state: $.ttftCellState($.snapshot.health.ttft, $.snapshot.metrics.ttft),
                  })}
                />
              }
              {$.showThroughput ? (
                <MetricCell
                  {...ui.props({
                    'data-s-70e2c6782': '',
                    label: $.t('channelMonitorV2.metrics.tps'),
                    value: $.formatTps($.snapshot.metrics.tpm),
                    detail: $.t('channelMonitorV2.metrics.tpsDetail'),
                    title: $.exactTps($.snapshot.metrics.tpm),
                  })}
                />
              ) : null}
              {
                <MetricCell
                  {...ui.props({
                    'data-s-70e2c6782': '',
                    label: $.t('channelMonitorV2.metrics.cacheRate'),
                    value: $.formatPercent($.snapshot.metrics.cache_rate),
                    detail: $.t('channelMonitorV2.metrics.cacheDetail'),
                    state: $.snapshot.health.cache || $.snapshot.health.overall,
                  })}
                />
              }
              {$.showThroughput ? (
                <MetricCell
                  {...ui.props({
                    'data-s-70e2c6782': '',
                    label: $.t('channelMonitorV2.metrics.rpm'),
                    value: $.formatRate($.snapshot.metrics.rpm),
                    detail: $.t('channelMonitorV2.metrics.rpmDetail'),
                    title: $.exactRate($.snapshot.metrics.rpm),
                  })}
                />
              ) : null}
            </section>
          ) : $.loading ? (
            <section
              {...ui.dom({
                'data-s-70e2c6782': '',
                className: [
                  'views-user-channel-status-v2-view__section-2',
                  $.showThroughput
                    ? 'views-user-channel-status-v2-view__section-4'
                    : 'views-user-channel-status-v2-view__section-5',
                ],
                'aria-hidden': 'true',
              })}
            >
              {ui.list($.showThroughput ? 5 : 4, (i) => (
                <div
                  key={i}
                  data-s-70e2c6782=""
                  className="views-user-channel-status-v2-view__panel-11 loading-shimmer"
                />
              ))}
            </section>
          ) : null}
          {
            <div data-s-70e2c6782="" className="views-user-channel-status-v2-view__panel-12">
              {
                <MonitorTrendChart
                  {...ui.props({
                    'data-s-70e2c6782': '',
                    trend: $.snapshot?.trend || [],
                    coverage: $.snapshot?.coverage || null,
                    loading: $.loading && !$.snapshot,
                  })}
                />
              }
            </div>
          }
          {
            <section
              data-s-70e2c6782=""
              className="views-user-channel-status-v2-view__section-3 card monitor-glass-card"
            >
              {
                <div
                  data-s-70e2c6782=""
                  className="views-user-channel-status-v2-view__panel-14 monitor-detail-header"
                >
                  {
                    <nav
                      {...ui.dom({
                        'data-s-70e2c6782': '',
                        className:
                          'views-user-channel-status-v2-view__navigation tabs monitor-tabs monitor-detail-tabs',
                        role: 'tablist',
                        'aria-label': $.t('channelMonitorV2.tabs.aria'),
                      })}
                    >
                      {ui.list($.tabs, (item) => (
                        <button
                          key={item.value}
                          {...ui.dom({
                            'data-s-70e2c6782': '',
                            type: 'button',
                            role: 'tab',
                            className: [
                              'views-user-channel-status-v2-view__action-5 tab monitor-tabs__tab',
                              $.activeTab === item.value ? 'tab-active' : '',
                            ],
                            'aria-selected': $.activeTab === item.value,
                            onClick: () => {
                              $.activeTab = item.value
                            },
                          })}
                        >
                          {ui.text(item.label)}
                        </button>
                      ))}
                    </nav>
                  }
                </div>
              }
              {
                <div data-s-70e2c6782="" className="views-user-channel-status-v2-view__panel-15">
                  {$.activeTab === 'models' ? (
                    <div data-s-70e2c6782="" className="monitor-table-container table-container">
                      {
                        <table data-s-70e2c6782="" className="table monitor-table monitor-table--models">
                          {
                            <thead data-s-70e2c6782="">
                              {
                                <tr data-s-70e2c6782="">
                                  {
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.table.platformModel'))}
                                    </th>
                                  }
                                  {
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.successRate'))}
                                    </th>
                                  }
                                  {
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.ttftP50'))}
                                    </th>
                                  }
                                  {$.showThroughput ? (
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.tps'))}
                                    </th>
                                  ) : null}
                                  {
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.cacheRate'))}
                                    </th>
                                  }
                                  {$.showThroughput ? (
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.rpm'))}
                                    </th>
                                  ) : null}
                                </tr>
                              }
                            </thead>
                          }
                          {
                            <tbody data-s-70e2c6782="">
                              {ui.list($.modelRows, (row) => (
                                <tr
                                  key={`${row.platform}:${row.model}`}
                                  {...ui.dom({
                                    'data-s-70e2c6782': '',
                                    className:
                                      'views-user-channel-status-v2-view__row monitor-table__row--interactive',
                                    onClick: () => {
                                      $.drillModel(row)
                                    },
                                  })}
                                >
                                  {
                                    <td data-s-70e2c6782="">
                                      {
                                        <div
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__panel-17"
                                        >
                                          {
                                            <span
                                              {...ui.dom({
                                                'data-s-70e2c6782': '',
                                                className: $.statusDot(
                                                  row.health,
                                                  row.metrics.error_rate,
                                                  row.metrics.request_count,
                                                ),
                                                'aria-hidden': 'true',
                                              })}
                                            />
                                          }
                                          {
                                            <div data-s-70e2c6782="">
                                              {
                                                <span
                                                  data-s-70e2c6782=""
                                                  className="views-user-channel-status-v2-view__text-11"
                                                >
                                                  {ui.text(row.platform)}
                                                </span>
                                              }
                                              {
                                                <strong
                                                  data-s-70e2c6782=""
                                                  className="views-user-channel-status-v2-view__strong"
                                                >
                                                  {ui.text(
                                                    row.model === '__other__'
                                                      ? $.t('channelMonitorV2.otherModels')
                                                      : row.model,
                                                  )}
                                                </strong>
                                              }
                                            </div>
                                          }
                                        </div>
                                      }
                                    </td>
                                  }
                                  {
                                    <td data-s-70e2c6782="">
                                      {
                                        <span
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__text-12"
                                        >
                                          {ui.text($.formatPercent(1 - row.metrics.error_rate))}
                                        </span>
                                      }
                                      {
                                        <small
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__small"
                                        >
                                          {ui.text(
                                            $.t('channelMonitorV2.metrics.errorRateValue', {
                                              value: $.formatPercent(row.metrics.error_rate),
                                            }),
                                          )}
                                        </small>
                                      }
                                    </td>
                                  }
                                  {
                                    <td data-s-70e2c6782="">
                                      {
                                        <span
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__text-12"
                                        >
                                          {ui.text($.formatMs(row.metrics.ttft.p50_ms))}
                                        </span>
                                      }
                                      {
                                        <small
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__small"
                                        >
                                          {ui.text($.latencyDetail(row.metrics.ttft))}
                                        </small>
                                      }
                                    </td>
                                  }
                                  {$.showThroughput ? (
                                    <td
                                      {...ui.dom({
                                        'data-s-70e2c6782': '',
                                        title: $.exactTps(row.metrics.tpm),
                                      })}
                                    >
                                      {ui.text($.formatTps(row.metrics.tpm))}
                                    </td>
                                  ) : null}
                                  {
                                    <td data-s-70e2c6782="">
                                      {ui.text($.formatPercent(row.metrics.cache_rate))}
                                    </td>
                                  }
                                  {$.showThroughput ? (
                                    <td data-s-70e2c6782="">{ui.text($.formatRate(row.metrics.rpm))}</td>
                                  ) : null}
                                </tr>
                              ))}
                            </tbody>
                          }
                        </table>
                      }
                    </div>
                  ) : $.activeTab === 'errors' ? (
                    <div data-s-70e2c6782="" className="views-user-channel-status-v2-view__panel-18">
                      {ui.list($.errorRows, (row) => (
                        <div
                          key={row.category}
                          {...ui.dom({
                            'data-s-70e2c6782': '',
                            className: [
                              'views-user-channel-status-v2-view__panel-19',
                              row.ignored ? 'views-user-channel-status-v2-view__panel-25' : '',
                            ],
                          })}
                        >
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-70e2c6782': '',
                                variant: 'ghost',
                                type: 'button',
                                className: 'views-user-channel-status-v2-view__action-6',
                                onClick: () => {
                                  $.toggleError(row.category)
                                },
                              })}
                            >
                              {
                                <span
                                  data-s-70e2c6782=""
                                  className="views-user-channel-status-v2-view__text-13"
                                >
                                  {
                                    <span
                                      data-s-70e2c6782=""
                                      className="views-user-channel-status-v2-view__text-14"
                                    >
                                      {ui.text($.errorLabel(row.category))}
                                    </span>
                                  }
                                  {row.ignored ? (
                                    <span
                                      data-s-70e2c6782=""
                                      className="views-user-channel-status-v2-view__text-15 badge badge-gray"
                                    >
                                      {ui.text($.t('channelMonitorV2.ignored'))}
                                    </span>
                                  ) : null}
                                </span>
                              }
                              {
                                <span
                                  data-s-70e2c6782=""
                                  className="views-user-channel-status-v2-view__text-16"
                                >
                                  {
                                    <i
                                      {...ui.dom({
                                        'data-s-70e2c6782': '',
                                        className: [
                                          'views-user-channel-status-v2-view__i',
                                          row.ignored
                                            ? 'views-user-channel-status-v2-view__i-2'
                                            : 'views-user-channel-status-v2-view__i-3',
                                        ],
                                        style: {
                                          width: `${Math.max(2, row.rate * 100)}%`,
                                        },
                                      })}
                                    />
                                  }
                                </span>
                              }
                              {
                                <small
                                  {...ui.dom({
                                    'data-s-70e2c6782': '',
                                    className: [
                                      'views-user-channel-status-v2-view__small-2',
                                      row.ignored
                                        ? 'views-user-channel-status-v2-view__text-5'
                                        : 'views-user-channel-status-v2-view__small-3',
                                    ],
                                  })}
                                >
                                  {ui.text($.formatPercent(row.rate))}
                                </small>
                              }
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-70e2c6782': '',
                                    name: 'chevronDown',
                                    size: 'sm',
                                    className: [
                                      'views-user-channel-status-v2-view__icon-2',
                                      $.expandedErrors.has(row.category)
                                        ? 'views-user-channel-status-v2-view__icon-3'
                                        : '',
                                    ],
                                  })}
                                />
                              }
                            </LiquidButton>
                          }
                          {$.expandedErrors.has(row.category) ? (
                            <div data-s-70e2c6782="" className="views-user-channel-status-v2-view__panel-20">
                              {$.isAdmin && (row.details || []).length ? (
                                ui.list(row.details || [], (detail, index) => (
                                  <div
                                    key={`${row.category}:${index}:${detail.message}`}
                                    data-s-70e2c6782=""
                                    className="views-user-channel-status-v2-view__panel-21"
                                  >
                                    {
                                      <div
                                        data-s-70e2c6782=""
                                        className="views-user-channel-status-v2-view__panel-22"
                                      >
                                        {
                                          <span
                                            data-s-70e2c6782=""
                                            className="views-user-channel-status-v2-view__text-17 badge badge-gray"
                                          >
                                            {ui.text(detail.platform || '-')}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-70e2c6782=""
                                            className="views-user-channel-status-v2-view__text-18"
                                          >
                                            {ui.text(detail.model || '-')}
                                          </span>
                                        }
                                        {detail.status_code ? (
                                          <span
                                            data-s-70e2c6782=""
                                            className="views-user-channel-status-v2-view__text-5"
                                          >
                                            {ui.text(
                                              $.t('channelMonitorV2.errorDetail.http', {
                                                code: detail.status_code,
                                              }),
                                            )}
                                          </span>
                                        ) : null}
                                        {detail.upstream_status_code ? (
                                          <span
                                            data-s-70e2c6782=""
                                            className="views-user-channel-status-v2-view__text-5"
                                          >
                                            {ui.text(
                                              $.t('channelMonitorV2.errorDetail.upstream', {
                                                code: detail.upstream_status_code,
                                              }),
                                            )}
                                          </span>
                                        ) : null}
                                        {
                                          <span
                                            data-s-70e2c6782=""
                                            className="views-user-channel-status-v2-view__text-19"
                                          >
                                            {'×'}
                                            {ui.text(detail.count)}
                                          </span>
                                        }
                                      </div>
                                    }
                                    {
                                      <p
                                        data-s-70e2c6782=""
                                        className="views-user-channel-status-v2-view__description-3"
                                      >
                                        {ui.text(
                                          detail.message ||
                                            detail.error_type ||
                                            $.t('channelMonitorV2.errorDetail.noMessage'),
                                        )}
                                      </p>
                                    }
                                  </div>
                                ))
                              ) : (
                                <p data-s-70e2c6782="" className="views-user-channel-status-v2-view__small">
                                  {ui.text($.t('channelMonitorV2.errorDetail.empty'))}
                                </p>
                              )}
                            </div>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  ) : (
                    <div data-s-70e2c6782="" className="monitor-table-container table-container">
                      {
                        <table data-s-70e2c6782="" className="table monitor-table monitor-table--users">
                          {
                            <thead data-s-70e2c6782="">
                              {
                                <tr data-s-70e2c6782="">
                                  {
                                    <th
                                      data-s-70e2c6782=""
                                      className="views-user-channel-status-v2-view__heading-2"
                                    >
                                      {ui.text($.t('channelMonitorV2.table.rank'))}
                                    </th>
                                  }
                                  {<th data-s-70e2c6782="">{ui.text($.t('channelMonitorV2.table.user'))}</th>}
                                  {
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.successRate'))}
                                    </th>
                                  }
                                  {
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.ttftP50'))}
                                    </th>
                                  }
                                  {$.showThroughput ? (
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.tps'))}
                                    </th>
                                  ) : null}
                                  {
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.cacheRate'))}
                                    </th>
                                  }
                                  {$.showThroughput ? (
                                    <th data-s-70e2c6782="">
                                      {ui.text($.t('channelMonitorV2.metrics.rpm'))}
                                    </th>
                                  ) : null}
                                </tr>
                              }
                            </thead>
                          }
                          {
                            <tbody data-s-70e2c6782="">
                              {ui.list($.userRows, (row) => (
                                <tr
                                  key={row.user_id || row.display_label}
                                  {...ui.dom({
                                    'data-s-70e2c6782': '',
                                    className: row.is_self ? 'views-user-channel-status-v2-view__row-2' : '',
                                  })}
                                >
                                  {
                                    <td data-s-70e2c6782="">
                                      {
                                        <MonitorRankBadge
                                          {...ui.props({ 'data-s-70e2c6782': '', rank: row.rank })}
                                        />
                                      }
                                    </td>
                                  }
                                  {
                                    <td data-s-70e2c6782="">
                                      {
                                        <strong
                                          {...ui.dom({
                                            'data-s-70e2c6782': '',
                                            className: [
                                              'views-user-channel-status-v2-view__strong-2',
                                              row.is_self
                                                ? 'views-user-channel-status-v2-view__strong-3'
                                                : 'views-user-channel-status-v2-view__strong-4',
                                            ],
                                          })}
                                        >
                                          {ui.text(row.display_label)}{' '}
                                          {row.is_self ? (
                                            <span
                                              data-s-70e2c6782=""
                                              className="views-user-channel-status-v2-view__text-20 badge badge-primary"
                                            >
                                              {ui.text($.t('channelMonitorV2.currentUser'))}
                                            </span>
                                          ) : null}
                                        </strong>
                                      }
                                    </td>
                                  }
                                  {
                                    <td data-s-70e2c6782="">
                                      {
                                        <span
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__text-12"
                                        >
                                          {ui.text($.formatPercent(1 - row.metrics.error_rate))}
                                        </span>
                                      }
                                      {
                                        <small
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__small"
                                        >
                                          {ui.text(
                                            $.t('channelMonitorV2.metrics.errorRateValue', {
                                              value: $.formatPercent(row.metrics.error_rate),
                                            }),
                                          )}
                                        </small>
                                      }
                                    </td>
                                  }
                                  {
                                    <td data-s-70e2c6782="">
                                      {
                                        <span
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__text-12"
                                        >
                                          {ui.text($.formatMs(row.metrics.ttft.p50_ms))}
                                        </span>
                                      }
                                      {
                                        <small
                                          data-s-70e2c6782=""
                                          className="views-user-channel-status-v2-view__small"
                                        >
                                          {ui.text($.latencyDetail(row.metrics.ttft))}
                                        </small>
                                      }
                                    </td>
                                  }
                                  {$.showThroughput ? (
                                    <td
                                      {...ui.dom({
                                        'data-s-70e2c6782': '',
                                        title: $.exactTps(row.metrics.tpm),
                                      })}
                                    >
                                      {ui.text($.formatTps(row.metrics.tpm))}
                                    </td>
                                  ) : null}
                                  {
                                    <td data-s-70e2c6782="">
                                      {ui.text($.formatPercent(row.metrics.cache_rate))}
                                    </td>
                                  }
                                  {$.showThroughput ? (
                                    <td data-s-70e2c6782="">{ui.text($.formatRate(row.metrics.rpm))}</td>
                                  ) : null}
                                </tr>
                              ))}
                            </tbody>
                          }
                        </table>
                      }
                    </div>
                  )}
                  {$.tabLoading ? (
                    <div
                      data-s-70e2c6782=""
                      className="views-user-channel-status-v2-view__panel-23 empty-state"
                    >
                      {ui.text($.t('common.loading'))}
                    </div>
                  ) : $.activeRowsEmpty ? (
                    <div
                      data-s-70e2c6782=""
                      className="views-user-channel-status-v2-view__panel-24 empty-state"
                    >
                      {
                        <p
                          data-s-70e2c6782=""
                          className="views-user-channel-status-v2-view__description-4 empty-state-title"
                        >
                          {ui.text(
                            $.bootstrapActive
                              ? $.t('channelMonitorV2.bootstrap.title')
                              : $.t('channelMonitorV2.empty.title'),
                          )}
                        </p>
                      }
                      {
                        <p data-s-70e2c6782="" className="empty-state-description">
                          {ui.text(
                            $.bootstrapActive
                              ? $.t('channelMonitorV2.bootstrap.description')
                              : $.t('channelMonitorV2.empty.description'),
                          )}
                        </p>
                      }
                    </div>
                  ) : null}
                </div>
              }
            </section>
          }
        </div>
      }
    </AppLayout>
  )
})
