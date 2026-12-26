import { usePageLoading } from '@/composables/usePageLoading'
import { readListPage } from '@/composables/usePageRequest'
import ColumnPicker from '@/components/common/ColumnPicker'
import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import { ref, reactive, computed, onMounted, onUnmounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { saveAs } from 'file-saver'
import { useRoute, useRouter } from '@/router/navigation'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import { adminUsageAPI } from '@/api/admin/usage'
import { getPageSizePreferences, getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { formatReasoningEffortMapping } from '@/utils/format'
import { getUsageServiceTierLabel } from '@/utils/usageServiceTier'
import { resolveUsageRequestType, requestTypeToLegacyStream } from '@/utils/usageRequestType'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import DateRangePicker from '@/components/common/DateRangePicker'
import UsageStatsCards from '@/components/admin/usage/UsageStatsCards'
import ListPage, { ListFilterButton } from '@/components/layout/ListPage'
import UsageFilters from '@/components/admin/usage/UsageFilters'
import IpGeoBatchToolbar from '@/components/common/IpGeoBatchToolbar'
import UsageTable from '@/components/admin/usage/UsageTable'
import UsageCleanupDialog from '@/components/admin/usage/UsageCleanupDialog'
import UsageExportProgress from '@/components/admin/usage/UsageExportProgress'
import UserTokenRanking from '@/components/admin/usage/UserTokenRanking'
import ReceiptReview from '@/components/admin/usage/ReceiptReview'
import UserBalanceHistoryModal from '@/components/admin/user/UserBalanceHistoryModal'
import OpsErrorLogTable from '@/views/admin/ops/components/OpsErrorLogTable'
import OpsErrorDetailModal from '@/views/admin/ops/components/OpsErrorDetailModal'
import { listErrorLogs } from '@/api/admin/ops'
import type { OpsErrorLog } from '@/api/admin/ops'
import ModelDistributionChart from '@/components/charts/ModelDistributionChart'
import GroupDistributionChart from '@/components/charts/GroupDistributionChart'
import TokenUsageTrend from '@/components/charts/TokenUsageTrend'
import EndpointDistributionChart from '@/components/charts/EndpointDistributionChart'
import Icon from '@/components/icons/Icon'
import type { AdminUsageLog, TrendDataPoint, ModelStat, GroupStat, EndpointStat, AdminUser } from '@/types'
import type { AdminUsageStatsResponse, AdminUsageQueryParams } from '@/api/admin/usage'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { defaultDates, readRecordFilters, recordPage, recordQuery } from './recordFilters'
import { forTrafficSection, type RecordView } from './traffic'
import TrafficRequestDialog from './TrafficRequestDialog'
import type { AdminUsageRoleScope } from '@/api/admin/usage'

import * as ui from '@/ui/view'

export default ui.view('TrafficRecords', ['section'], [], [], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  type DistributionMetric = 'tokens' | 'actual_cost'
  type EndpointSource = 'inbound' | 'upstream' | 'path'
  type ModelDistributionSource = 'requested' | 'upstream' | 'mapping'
  const route = useRoute()
  const router = useRouter()
  const { section } = ctx.inputs<{ section: RecordView }>()
  const initial = readRecordFilters(route.query, section)
  const adminUsageRoleScope = ref<AdminUsageRoleScope>(initial.role)
  const selectedRequest = handleRef<AdminUsageLog | null>(null)
  const cleanupVisible = ref(false)
  const requestSearch = ref(initial.filters.request_id ?? '')
  const failure = ref('')
  const usageFiltersRef = handleRef<React.ComponentRef<typeof UsageFilters> | null>(null)
  const rankingRef = handleRef<React.ComponentRef<typeof UserTokenRanking> | null>(null)
  const filterMode = section === 'records' ? 'usage' : section === 'errors' ? 'errors' : 'ranking'
  const usageApiBasePath = computed(() =>
    adminUsageRoleScope.value === 'admin' ? '/admin/accounts/admin-usage' : '/admin/usage',
  )
  const usageStats = ref<AdminUsageStatsResponse | null>(null)
  const adminUsageStats = ref<AdminUsageStatsResponse | null>(null)
  const usageLogs = ref<AdminUsageLog[]>([])
  const loading = ref(true)
  const exporting = ref(false)
  const trendData = ref<TrendDataPoint[]>([])
  const requestedModelStats = ref<ModelStat[]>([])
  const upstreamModelStats = ref<ModelStat[]>([])
  const mappingModelStats = ref<ModelStat[]>([])
  const groupStats = ref<GroupStat[]>([])
  const chartsLoading = ref(section === 'summary')
  const modelStatsLoading = ref(section === 'summary')
  const granularity = ref<'day' | 'hour'>('hour')
  const modelDistributionMetric = ref<DistributionMetric>('tokens')
  const modelDistributionSource = ref<ModelDistributionSource>('requested')
  const loadedModelSources = reactive<Record<ModelDistributionSource, boolean>>({
    requested: false,
    upstream: false,
    mapping: false,
  })
  const groupDistributionMetric = ref<DistributionMetric>('tokens')
  const endpointDistributionMetric = ref<DistributionMetric>('tokens')
  const endpointDistributionSource = ref<EndpointSource>('inbound')
  const inboundEndpointStats = ref<EndpointStat[]>([])
  const upstreamEndpointStats = ref<EndpointStat[]>([])
  const endpointPathStats = ref<EndpointStat[]>([])
  const endpointStatsLoading = ref(section === 'summary')
  usePageLoading(() => chartsLoading.value || modelStatsLoading.value || endpointStatsLoading.value)
  let abortController: AbortController | null = null
  let exportAbortController: AbortController | null = null
  let chartReqSeq = 0
  let statsReqSeq = 0
  let modelStatsReqSeq = 0
  const exportProgress = reactive({ show: false, progress: 0, current: 0, total: 0, estimatedTime: '' })
  // Balance history modal state
  const showBalanceHistoryModal = ref(false)
  const balanceHistoryUser = ref<AdminUser | null>(null)

  const breakdownFilters = computed(() => {
    const f: Record<string, any> = {}
    if (filters.value.user_id) f.user_id = filters.value.user_id
    if (filters.value.api_key_id) f.api_key_id = filters.value.api_key_id
    if (filters.value.account_id) f.account_id = filters.value.account_id
    if (filters.value.group_id) f.group_id = filters.value.group_id
    if (filters.value.request_type != null) f.request_type = filters.value.request_type
    if (filters.value.native_compaction_v2 != null)
      f.native_compaction_v2 = filters.value.native_compaction_v2
    if (filters.value.billing_type != null) f.billing_type = filters.value.billing_type
    if (filters.value.billing_mode) f.billing_mode = filters.value.billing_mode
    f.scope = adminUsageRoleScope.value
    return f
  })

  const modelNameOptions = computed(() =>
    Array.from(new Set([...requestedModelStats.value, ...usageLogs.value, ...errRows.value]
      .map(m => m.model).filter((name): name is string => !!name))).sort(),
  )

  const handleUserClick = async (userId: string) => {
    try {
      const user = await adminAPI.users.getById(userId, true)
      balanceHistoryUser.value = user
      showBalanceHistoryModal.value = true
    } catch {
      appStore.showError(t('admin.usage.failedToLoadUser'))
    }
  }


  const handleRankingSelectUser = (userId: string) => {
    const query = forTrafficSection(route.query, 'analysis', 'records')
    void router.push({ query: recordQuery(query, { ...filters.value, user_id: userId }, adminUsageRoleScope.value) })
  }

  const granularityOptions = computed(() => [
    { value: 'day', label: t('admin.dashboard.day') },
    { value: 'hour', label: t('admin.dashboard.hour') },
  ])
  const getGranularityForRange = (start: string, end: string): 'day' | 'hour' => {
    const startTime = new Date(`${start}T00:00:00`).getTime()
    const endTime = new Date(`${end}T00:00:00`).getTime()
    const daysDiff = Math.ceil((endTime - startTime) / (1000 * 60 * 60 * 24))
    return daysDiff <= 1 ? 'hour' : 'day'
  }
  const startDate = ref(initial.filters.start_date!)
  const endDate = ref(initial.filters.end_date!)
  const filters = ref<AdminUsageQueryParams>(initial.filters)
  const advancedCount = computed(() => Object.entries(filters.value).filter(([key, value]) =>
    !(adminUsageRoleScope.value === 'system' && key === 'request_type') &&
    !['start_date', 'end_date', 'request_id'].includes(key) && value !== undefined && value !== null && value !== '',
  ).length)
  const advanced = ref(advancedCount.value > 0)
  const pagination = reactive({ page: 1, page_size: getPersistedPageSize(), total: 0 })
  const sortState = reactive({
    sort_by: 'created_at',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  const loadRouteUserFilterLabel = async () => {
    const requestedUserId = filters.value.user_id
    if (!requestedUserId) return
    const userSearchRevision = usageFiltersRef.value?.getUserSearchRevision?.()

    const routeUserFilterIsCurrent = () =>
      filters.value.user_id === requestedUserId &&
      usageFiltersRef.value?.getUserSearchRevision?.() === userSearchRevision

    try {
      const user = await adminAPI.users.getById(requestedUserId, true)
      if (!routeUserFilterIsCurrent()) return
      usageFiltersRef.value?.setUserKeyword?.(user.email || String(requestedUserId))
    } catch {
      if (!routeUserFilterIsCurrent()) return
      usageFiltersRef.value?.setUserKeyword?.(String(requestedUserId))
    }
  }

  const onDateRangeChange = (range: { startDate: string; endDate: string; preset: string | null }) => {
    startDate.value = range.startDate
    endDate.value = range.endDate
    filters.value = {
      ...filters.value,
      start_date: range.startDate,
      end_date: range.endDate,
    }
    granularity.value = getGranularityForRange(range.startDate, range.endDate)
    applyFilters()
  }

  const buildUsageListParams = (page: number, size: number) => recordPage({
    ...filters.value,
    scope: adminUsageRoleScope.value,
    sort_by: sortState.sort_by,
    sort_order: sortState.sort_order,
  }, page, size)

  const loadLogs = async () => {
    abortController?.abort()
    const c = new AbortController()
    abortController = c
    failure.value = ''
    loading.value = true
    try {
      const res = await readListPage(pagination.page, next => adminAPI.usage.list(
        buildUsageListParams(next, pagination.page_size),
        { signal: c.signal, basePath: usageApiBasePath.value },
      ), () => !c.signal.aborted)
      if (!c.signal.aborted) {
        pagination.page = res.page
        usageLogs.value = res.items
        pagination.total = res.total
      }
    } catch (error: any) {
      if (error?.name !== 'AbortError' && error?.code !== 'ERR_CANCELED') {
        if (abortController !== c) return
        usageLogs.value = []
        pagination.total = 0
        failure.value = t('gatewayTraffic.recordsFailed')
      }
    } finally {
      if (abortController === c) loading.value = false
    }
  }
  const loadStats = async (force = false) => {
    const seq = ++statsReqSeq
    endpointStatsLoading.value = true
    try {
      const requestType = filters.value.request_type
      const legacyStream = requestType ? requestTypeToLegacyStream(requestType) : filters.value.stream
      const statsRequest = {
        ...filters.value,
        stream: legacyStream === null ? undefined : legacyStream,
        scope: adminUsageRoleScope.value,
        base_path: `${usageApiBasePath.value}/stats`,
        ...(force ? { nocache: 1 } : {}),
      }
      const [s, adminS] = await Promise.all([
        adminAPI.usage.getStats(statsRequest),
        adminUsageRoleScope.value === 'all'
          ? adminAPI.usage.getStats({
              ...filters.value,
              scope: 'admin',
              base_path: '/admin/accounts/admin-usage/stats',
              ...(force ? { nocache: 1 } : {}),
            })
          : Promise.resolve(null),
      ])
      if (seq !== statsReqSeq) return
      usageStats.value = s
      adminUsageStats.value = adminS
      inboundEndpointStats.value = s.endpoints || []
      upstreamEndpointStats.value = s.upstream_endpoints || []
      endpointPathStats.value = s.endpoint_paths || []
    } catch (error) {
      if (seq !== statsReqSeq) return
      usageStats.value = null
      adminUsageStats.value = null
      failure.value = t('usage.failedToLoad')
      inboundEndpointStats.value = []
      upstreamEndpointStats.value = []
      endpointPathStats.value = []
    } finally {
      if (seq === statsReqSeq) endpointStatsLoading.value = false
    }
  }

  // 失效模型统计缓存:仅标记需要重取,保留旧数据直到新数据到达(避免刷新时图表闪空)。
  const invalidateModelStatsCache = () => {
    loadedModelSources.requested = false
    loadedModelSources.upstream = false
    loadedModelSources.mapping = false
  }

  const loadModelStats = async (source: ModelDistributionSource, force = false) => {
    if (!force && loadedModelSources[source]) {
      return
    }

    const seq = ++modelStatsReqSeq
    modelStatsLoading.value = true
    try {
      const requestType = filters.value.request_type
      const legacyStream = requestType ? requestTypeToLegacyStream(requestType) : filters.value.stream
      const baseParams = {
        start_date: filters.value.start_date || startDate.value,
        end_date: filters.value.end_date || endDate.value,
        user_id: filters.value.user_id,
        model: filters.value.model,
        api_key_id: filters.value.api_key_id,
        account_id: filters.value.account_id,
        group_id: filters.value.group_id,
        request_type: requestType,
        stream: legacyStream === null ? undefined : legacyStream,
        native_compaction_v2: filters.value.native_compaction_v2,
        billing_type: filters.value.billing_type,
        billing_mode: filters.value.billing_mode,
        upstream_model_mismatch: filters.value.upstream_model_mismatch,
        scope: adminUsageRoleScope.value,
      }

      const response = await adminAPI.dashboard.getModelStats({ ...baseParams, model_source: source })

      if (seq !== modelStatsReqSeq) return

      const models = response.models || []
      if (source === 'requested') {
        requestedModelStats.value = models
      } else if (source === 'upstream') {
        upstreamModelStats.value = models
      } else {
        mappingModelStats.value = models
      }
      loadedModelSources[source] = true
    } catch (error) {
      if (seq !== modelStatsReqSeq) return
      if (section === 'summary') failure.value = t('usage.failedToLoad')
      if (source === 'requested') {
        requestedModelStats.value = []
      } else if (source === 'upstream') {
        upstreamModelStats.value = []
      } else {
        mappingModelStats.value = []
      }
      loadedModelSources[source] = false
    } finally {
      if (seq === modelStatsReqSeq) modelStatsLoading.value = false
    }
  }

  const loadChartData = async () => {
    const seq = ++chartReqSeq
    chartsLoading.value = true
    try {
      const requestType = filters.value.request_type
      const legacyStream = requestType ? requestTypeToLegacyStream(requestType) : filters.value.stream
      const snapshot = await adminAPI.dashboard.getSnapshotV2({
        start_date: filters.value.start_date || startDate.value,
        end_date: filters.value.end_date || endDate.value,
        granularity: granularity.value,
        user_id: filters.value.user_id,
        model: filters.value.model,
        api_key_id: filters.value.api_key_id,
        account_id: filters.value.account_id,
        group_id: filters.value.group_id,
        request_type: requestType,
        stream: legacyStream === null ? undefined : legacyStream,
        native_compaction_v2: filters.value.native_compaction_v2,
        billing_type: filters.value.billing_type,
        billing_mode: filters.value.billing_mode,
        upstream_model_mismatch: filters.value.upstream_model_mismatch,
        scope: adminUsageRoleScope.value,
        include_stats: false,
        include_trend: true,
        include_model_stats: false,
        include_group_stats: true,
        include_users_trend: false,
      })
      if (seq !== chartReqSeq) return
      trendData.value = snapshot.trend || []
      groupStats.value = snapshot.groups || []
    } catch (error) {
      if (seq !== chartReqSeq) return
      trendData.value = []
      groupStats.value = []
      failure.value = t('usage.failedToLoad')
    } finally {
      if (seq === chartReqSeq) chartsLoading.value = false
    }
  }

  // The active section owns its requests. Do not fetch charts, rows and errors together.
  const loadSection = (force = false) => {
    failure.value = ''
    invalidateModelStatsCache()
    if (advanced.value && section !== 'summary') void loadModelStats('requested', true)
    if (section === 'summary') {
      void loadModelStats(modelDistributionSource.value, true)
      void loadStats(force)
      void loadChartData()
    } else if (section === 'records') void loadLogs()
    else if (section === 'errors') void loadAdminErrors()
    else if (force) rankingRef.value?.reload()
  }

  const applyFilters = () => {
    pagination.page = 1
    errPage.value = 1
    const query = recordQuery(route.query, filters.value, adminUsageRoleScope.value)
    void router.replace({ query })
    loadSection()
  }
  const refreshData = () => loadSection(true)
  const setScope = (value: string) => {
    if (value !== 'admin' && value !== 'regular' && value !== 'system' && value !== 'all') return
    const previous = adminUsageRoleScope.value
    adminUsageRoleScope.value = value
    const next = { ...filters.value, user_id: undefined, api_key_id: undefined }
    if (previous === 'system') next.request_type = undefined
    if (value === 'system') {
      filters.value = readRecordFilters(recordQuery({}, next, value), section).filters
    } else {
      filters.value = next
    }
    applyFilters()
  }
  const filterRequest = (text: string) => {
    requestSearch.value = text.trim()
    filters.value.request_id = requestSearch.value || undefined
    applyFilters()
  }
  const resetFilters = () => {
    requestSearch.value = ''
    advanced.value = false
    adminUsageRoleScope.value = 'all'
    const range = defaultDates()
    startDate.value = range.start
    endDate.value = range.end
    filters.value = {
      start_date: startDate.value,
      end_date: endDate.value,
      request_type: undefined,
      native_compaction_v2: null,
      billing_type: null,
      billing_mode: undefined,
    }
    granularity.value = getGranularityForRange(startDate.value, endDate.value)
    applyFilters()
  }
  const handlePageChange = (p: number) => {
    pagination.page = p
    loadLogs()
  }
  const handlePageSizeChange = (s: number) => {
    pagination.page_size = s
    pagination.page = 1
    loadLogs()
  }
  const handleSort = (key: string, order: 'asc' | 'desc') => {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    loadLogs()
  }

  const handleIpGeoBatchFailed = () => {
    appStore.showError(t('usage.ipGeo.batchFailed'))
  }
  const cancelExport = () => exportAbortController?.abort()
  const getRequestTypeLabel = (log: AdminUsageLog): string => {
    const requestType = resolveUsageRequestType(log)
    if (log.system_test) return t('usage.systemTest')
    if (requestType === 'test') return t('usage.testRequest')
    if (requestType === 'cyber') return t('usage.cyber')
    if (requestType === 'live') return t('usage.live')
    if (requestType === 'ws_v2') return t('usage.ws')
    if (requestType === 'stream') return t('usage.stream')
    if (requestType === 'sync') return t('usage.sync')
    return t('usage.unknown')
  }

  const exportToExcel = async () => {
    if (exporting.value) return
    exporting.value = true
    exportProgress.show = true
    const c = new AbortController()
    const exportFilters = buildUsageListParams(1, 100)
    const basePath = usageApiBasePath.value
    exportAbortController = c
    try {
      let p = 1
      let total = 0
      let exportedCount = 0
      const XLSX = await import('xlsx')
      const headers = [
        t('usage.time'),
        t('admin.usage.user'),
        t('profile.username'),
        t('usage.apiKeyFilter'),
        t('admin.usage.account'),
        t('usage.requestedModel'),
        t('usage.sentUpstreamModel'),
        t('usage.upstreamResponseModel'),
        t('usage.upstreamModelMismatch'),
        t('usage.reasoningEffort'),
        t('admin.usage.group'),
        t('usage.inboundEndpoint'),
        t('usage.upstreamEndpoint'),
        t('usage.type'),
        t('usage.serviceTier'),
        t('usage.nativeCompactionV2'),
        t('admin.usage.inputTokens'),
        t('admin.usage.outputTokens'),
        t('admin.usage.cacheReadTokens'),
        t('admin.usage.cacheCreationTokens'),
        t('admin.usage.inputCost'),
        t('admin.usage.outputCost'),
        t('usage.imageInputCost'),
        t('usage.imageOutputCost'),
        t('admin.usage.cacheReadCost'),
        t('admin.usage.cacheCreationCost'),
        t('usage.rate'),
        t('usage.accountMultiplier'),
        t('usage.standardCost'),
        t('usage.billedPoints'),
        t('usage.accountBilled'),
        t('usage.firstToken'),
        t('usage.duration'),
        t('admin.usage.requestId'),
        t('admin.usage.upstreamRequestId'),
        t('usage.userAgent'),
        t('admin.usage.ipAddress'),
      ]
      const ws = XLSX.utils.aoa_to_sheet([headers])
      while (true) {
        const res = await adminUsageAPI.list({ ...exportFilters, page: p }, {
          signal: c.signal,
          basePath,
        })
        if (c.signal.aborted) break
        if (p === 1) {
          total = res.total
          exportProgress.total = total
        }
        const rows = (res.items || []).map((log: AdminUsageLog) => [
          log.created_at,
          log.system_test ? t('usage.systemTest') : log.user?.email || '',
          log.system_test ? '' : log.user?.username || '',
          log.system_test ? '' : log.request_type === 'test' ? t('usage.testRequest') : log.api_key?.name || '',
          log.account?.name || '',
          log.model,
          log.upstream_model || log.model,
          log.upstream_response_model || '',
          log.upstream_model_mismatch == null
            ? ''
            : t(log.upstream_model_mismatch ? 'common.yes' : 'common.no'),
          formatReasoningEffortMapping(log.requested_reasoning_effort, log.reasoning_effort),
          log.group?.name || '',
          log.inbound_endpoint || '',
          log.upstream_endpoint || '',
          getRequestTypeLabel(log),
          getUsageServiceTierLabel(log.service_tier, t),
          t(log.native_compaction_v2 ? 'common.yes' : 'common.no'),
          log.input_tokens,
          log.output_tokens,
          log.cache_read_tokens,
          log.cache_creation_tokens,
          log.input_cost?.toFixed(6) || '0.000000',
          log.output_cost?.toFixed(6) || '0.000000',
          log.image_input_cost ?? 0,
          log.image_output_cost ?? 0,
          log.cache_read_cost?.toFixed(6) || '0.000000',
          log.cache_creation_cost?.toFixed(6) || '0.000000',
          log.rate_multiplier?.toPrecision(4) || '1.00',
          (log.account_rate_multiplier ?? 1).toPrecision(4),
          log.total_cost?.toFixed(6) || '0.000000',
          log.actual_cost?.toFixed(8) || '0.00000000',
          (log.account_billed_points ?? (log.account_stats_cost ?? log.total_cost) * (log.account_rate_multiplier ?? 1)).toFixed(8),
          log.first_token_ms ?? '',
          log.duration_ms,
          log.request_id || '',
          log.upstream_request_id || '',
          log.user_agent || '',
          log.ip_address || '',
        ])
        if (rows.length) {
          XLSX.utils.sheet_add_aoa(ws, rows, { origin: -1 })
        }
        exportedCount += rows.length
        exportProgress.current = exportedCount
        exportProgress.progress = total > 0 ? Math.min(100, Math.round((exportedCount / total) * 100)) : 0
        if (exportedCount >= total || res.items.length < 100) break
        p++
      }
      if (!c.signal.aborted) {
        const wb = XLSX.utils.book_new()
        XLSX.utils.book_append_sheet(wb, ws, 'Usage')
        saveAs(
          new Blob([XLSX.write(wb, { bookType: 'xlsx', type: 'array' })], {
            type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
          }),
          `usage_${exportFilters.start_date}_to_${exportFilters.end_date}.xlsx`,
        )
        appStore.showSuccess(t('usage.exportSuccess'))
      }
    } catch (error) {
      if (!c.signal.aborted) appStore.showError(t('usage.exportFailed'))
    } finally {
      if (exportAbortController === c) {
        exportAbortController = null
        exporting.value = false
        exportProgress.show = false
      }
    }
  }

  // Column visibility
  const ALWAYS_VISIBLE = ['details', 'user', 'created_at']
  const DEFAULT_HIDDEN_COLUMNS = [
    'username', 'endpoint', 'billing_mode', 'stream', 'ip_address', 'reasoning_effort',
    'request_id', 'upstream_request_id', 'user_agent',
  ]
  const HIDDEN_COLUMNS_KEY = 'usage-hidden-columns'
  const HIDDEN_COLUMNS_VERSION_KEY = 'usage-hidden-columns-version'
  // 隐藏列版本链：每级只把当级新增列加入隐藏集，不重置用户已显式打开的列。
  const HIDDEN_COLUMNS_PREV_VERSION = 'request-id-hidden-by-default'
  const HIDDEN_COLUMNS_CURRENT_VERSION = 'upstream-request-id-hidden-by-default'

  const allColumns = computed(() => [
    { key: 'details', label: t('gatewayTraffic.detail'), width: '4.5rem', sortable: false },
    { key: 'created_at', label: t('usage.time'), sortable: true },
    { key: 'user', label: t('admin.usage.user'), sortable: false },
    { key: 'username', label: t('profile.username'), sortable: false },
    { key: 'api_key', label: t('usage.apiKeyFilter'), sortable: false },
    { key: 'account', label: t('admin.usage.account'), sortable: false },
    { key: 'model', label: t('usage.model'), sortable: true },
    { key: 'reasoning_effort', label: t('usage.reasoningEffort'), sortable: false },
    { key: 'endpoint', label: t('usage.endpoint'), sortable: false },
    { key: 'group', label: t('admin.usage.group'), sortable: false },
    { key: 'stream', label: t('usage.type'), sortable: false },
    { key: 'billing_mode', label: t('admin.usage.billingMode'), sortable: false },
    { key: 'tokens', label: t('usage.tokens'), sortable: false },
    { key: 'cost', label: t('usage.cost'), sortable: false },
    { key: 'latency', label: t('usage.latency'), sortable: false },
    { key: 'request_id', label: t('admin.usage.requestId'), sortable: false },
    { key: 'upstream_request_id', label: t('admin.usage.upstreamRequestId'), sortable: false },
    { key: 'user_agent', label: t('usage.userAgent'), sortable: false },
    { key: 'ip_address', label: t('admin.usage.ipAddress'), sortable: false },
  ])

  const hiddenColumns = reactive<Set<string>>(new Set())

  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => !ALWAYS_VISIBLE.includes(col.key)),
  )

  const visibleColumns = computed(() =>
    allColumns.value.filter((col) => ALWAYS_VISIBLE.includes(col.key) || !hiddenColumns.has(col.key)),
  )

  const isColumnVisible = (key: string) => !hiddenColumns.has(key)

  const toggleColumn = (key: string) => {
    if (hiddenColumns.has(key)) {
      hiddenColumns.delete(key)
    } else {
      hiddenColumns.add(key)
    }
    try {
      localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify([...hiddenColumns]))
      localStorage.setItem(HIDDEN_COLUMNS_VERSION_KEY, HIDDEN_COLUMNS_CURRENT_VERSION)
    } catch (e) {
      console.error('Failed to save columns:', e)
    }
  }

  // ---- 错误请求 tab 列设置(与用量明细同机制,独立存储) ----
  const ERR_ALWAYS_VISIBLE = ['user', 'status', 'created_at', 'actions']
  const ERR_DEFAULT_HIDDEN_COLUMNS = ['user_agent']
  const ERR_HIDDEN_COLUMNS_KEY = 'usage-error-hidden-columns'

  // key 集合须与 OpsErrorLogTable 内部 allColumns 一致
  const errAllColumns = computed(() => [
    { key: 'user', label: t('admin.ops.errorLog.user') },
    { key: 'api_key', label: t('admin.ops.errorLog.apiKey') },
    { key: 'account', label: t('admin.ops.errorLog.account') },
    { key: 'platform', label: t('admin.ops.errorLog.platform') },
    { key: 'model', label: t('admin.ops.errorLog.model') },
    { key: 'endpoint', label: t('admin.ops.errorLog.endpoint') },
    { key: 'group', label: t('admin.ops.errorLog.group') },
    { key: 'type', label: t('admin.ops.errorLog.type') },
    { key: 'category', label: t('usage.errors.category') },
    { key: 'status', label: t('admin.ops.errorLog.status') },
    { key: 'message', label: t('admin.ops.errorLog.message') },
    { key: 'created_at', label: t('admin.ops.errorLog.time') },
    { key: 'user_agent', label: t('usage.userAgent') },
    { key: 'client_ip', label: t('admin.ops.errorLog.ip') },
    { key: 'actions', label: t('admin.ops.errorLog.action') },
  ])

  const errHiddenColumns = reactive<Set<string>>(new Set())

  const errToggleableColumns = computed(() =>
    errAllColumns.value.filter((col) => !ERR_ALWAYS_VISIBLE.includes(col.key)),
  )

  const errVisibleColumnKeys = computed(() =>
    errAllColumns.value
      .filter((col) => ERR_ALWAYS_VISIBLE.includes(col.key) || !errHiddenColumns.has(col.key))
      .map((col) => col.key),
  )

  const toggleErrColumn = (key: string) => {
    if (errHiddenColumns.has(key)) {
      errHiddenColumns.delete(key)
    } else {
      errHiddenColumns.add(key)
    }
    try {
      localStorage.setItem(ERR_HIDDEN_COLUMNS_KEY, JSON.stringify([...errHiddenColumns]))
    } catch (e) {
      console.error('Failed to save error columns:', e)
    }
  }

  const loadSavedErrColumns = () => {
    try {
      const saved = localStorage.getItem(ERR_HIDDEN_COLUMNS_KEY)
      const keys = saved ? (JSON.parse(saved) as string[]) : ERR_DEFAULT_HIDDEN_COLUMNS
      keys.forEach((key) => errHiddenColumns.add(key))
    } catch {
      ERR_DEFAULT_HIDDEN_COLUMNS.forEach((key) => errHiddenColumns.add(key))
    }
  }

  // Each table keeps its own saved column settings.
  const currentToggleableColumns = computed(() =>
    filterMode === 'errors' ? errToggleableColumns.value : toggleableColumns.value,
  )
  const isCurrentColumnVisible = (key: string) =>
    filterMode === 'errors' ? !errHiddenColumns.has(key) : isColumnVisible(key)
  const toggleCurrentColumn = (key: string) =>
    filterMode === 'errors' ? toggleErrColumn(key) : toggleColumn(key)

  const loadSavedColumns = () => {
    try {
      const saved = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      if (saved) {
        const preferences: unknown = JSON.parse(saved)
        if (Array.isArray(preferences)) {
          for (const key of preferences) if (typeof key === 'string') hiddenColumns.add(key)
        }
        const savedVersion = localStorage.getItem(HIDDEN_COLUMNS_VERSION_KEY)
        if (savedVersion !== HIDDEN_COLUMNS_CURRENT_VERSION) {
          if (savedVersion !== HIDDEN_COLUMNS_PREV_VERSION) {
            hiddenColumns.add('request_id')
          }
          hiddenColumns.add('upstream_request_id')
          localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify([...hiddenColumns]))
          localStorage.setItem(HIDDEN_COLUMNS_VERSION_KEY, HIDDEN_COLUMNS_CURRENT_VERSION)
        }
      } else {
        DEFAULT_HIDDEN_COLUMNS.forEach((key) => {
          hiddenColumns.add(key)
        })
        localStorage.setItem(HIDDEN_COLUMNS_VERSION_KEY, HIDDEN_COLUMNS_CURRENT_VERSION)
      }
    } catch {
      DEFAULT_HIDDEN_COLUMNS.forEach((key) => {
        hiddenColumns.add(key)
      })
    }
  }

  // Error tab state
  const errRows = ref<OpsErrorLog[]>([])
  const errLoading = ref(true)
  const errPage = ref(1)
  const errorSizes = getPageSizePreferences(500)
  const errPageSize = ref(errorSizes.pageSize)
  const errTotal = ref(0)
  const errSortBy = ref('created_at')
  const errSortOrder = ref<'asc' | 'desc'>('desc')
  const showErrorModal = ref(false)
  const selectedErrorId = ref<string | null>(null)

  // 注意：'YYYY-MM-DDT00:00:00' 无时区后缀，按本地时区解析后再转 UTC——与页面其它日期处理语义一致，刻意如此，勿改成 'T00:00:00Z'
  const toRFC3339 = (d: string | undefined, endOfDay = false): string | undefined =>
    d ? new Date(d + (endOfDay ? 'T23:59:59.999' : 'T00:00:00')).toISOString() : undefined

  let errorSequence = 0
  const loadAdminErrors = async () => {
    const sequence = ++errorSequence
    failure.value = ''
    errLoading.value = true
    try {
      const resp = await readListPage(errPage.value, next => listErrorLogs({
        page: next,
        page_size: errPageSize.value,
        view: 'all',
        start_time: toRFC3339(filters.value.start_date),
        end_time: toRFC3339(filters.value.end_date, true),
        user_id: filters.value.user_id ?? undefined,
        api_key_id: filters.value.api_key_id ?? undefined,
        scope: adminUsageRoleScope.value === 'system' ? 'all' : adminUsageRoleScope.value,
        account_id: filters.value.account_id ?? undefined,
        group_id: filters.value.group_id ?? undefined,
        model: filters.value.model || undefined,
        phase: filters.value.error_phase || undefined,
        category: filters.value.error_category || undefined,
        status_codes: filters.value.status_code != null ? String(filters.value.status_code) : undefined,
        sort_by: errSortBy.value,
        sort_order: errSortOrder.value,
      }), () => sequence === errorSequence)
      if (sequence !== errorSequence) return
      errPage.value = resp.page
      errRows.value = resp.items
      errTotal.value = resp.total
    } catch (error) {
      if (sequence !== errorSequence) return
      errRows.value = []
      errTotal.value = 0
      failure.value = t('usage.errors.failedToLoad')
    } finally {
      if (sequence === errorSequence) errLoading.value = false
    }
  }

  const onErrSort = (sortBy: string, sortOrder: 'asc' | 'desc') => {
    errSortBy.value = sortBy
    errSortOrder.value = sortOrder
    errPage.value = 1
    loadAdminErrors()
  }
  const onErrPage = (p: number) => {
    errPage.value = p
    loadAdminErrors()
  }
  const onErrPageSize = (s: number) => {
    errPageSize.value = s
    errPage.value = 1
    loadAdminErrors()
  }
  const openError = (id: string) => {
    selectedErrorId.value = id
    showErrorModal.value = true
  }


  onMounted(() => {
    granularity.value = getGranularityForRange(startDate.value, endDate.value)
    loadSavedColumns()
    loadSavedErrColumns()
    void loadRouteUserFilterLabel()
    loadSection()
  })

  onUnmounted(() => {
    abortController?.abort()
    exportAbortController?.abort()
    chartReqSeq++
    statsReqSeq++
    modelStatsReqSeq++
    errorSequence++
  })

  watch(advanced, open => {
    if (open && section !== 'summary' && !modelStatsLoading.value) void loadModelStats('requested')
  })
  watch(modelDistributionSource, source => { void loadModelStats(source) })
  // Back/forward can change a user or a date without remounting this section.
  watch(() => route.query, query => {
    const next = readRecordFilters(query, section)
    const normalized = readRecordFilters(recordQuery({}, filters.value, adminUsageRoleScope.value), section)
    if (JSON.stringify(normalized) === JSON.stringify(next)) return
    adminUsageRoleScope.value = next.role
    filters.value = next.filters
    if (advancedCount.value > 0) advanced.value = true
    requestSearch.value = next.filters.request_id ?? ''
    startDate.value = next.filters.start_date!
    endDate.value = next.filters.end_date!
    granularity.value = getGranularityForRange(startDate.value, endDate.value)
    pagination.page = 1
    errPage.value = 1
    void loadRouteUserFilterLabel()
    loadSection()
  })

  const columnMenu = () => (
    <ColumnPicker columns={currentToggleableColumns.value} isVisible={isCurrentColumnVisible} onToggle={toggleCurrentColumn} />
  )

  const primaryFilters = () => (
    <div className="admin-row traffic-record-filters">
      <DateRangePicker startDate={startDate.value} endDate={endDate.value} onChange={onDateRangeChange} />
      <Select modelValue={adminUsageRoleScope.value} ariaLabel={t('gatewayTraffic.role')}
        options={[
          { label: t('gatewayTraffic.allRoles'), value: 'all' },
          { label: t('gatewayTraffic.users'), value: 'regular' },
          { label: t('gatewayTraffic.admins'), value: 'admin' },
          ...((section === 'records' || section === 'summary') ? [{ label: t('usage.systemTest'), value: 'system' }] : []),
        ]} onUpdateModelValue={setScope} />
      {section === 'summary' && <Select modelValue={granularity.value} options={granularityOptions.value}
        ariaLabel={t('admin.dashboard.granularity')} onUpdateModelValue={(value: 'hour' | 'day') => {
          granularity.value = value
          void loadChartData()
        }} />}
      {section === 'records' && <form className="traffic-id-search min-w-0 grow"
        onSubmit={event => { event.preventDefault(); filterRequest(requestSearch.value) }}>
        <InputGroup>
          <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
          <InputGroupInput aria-label={t('admin.usage.requestId')} autoComplete="off"
            placeholder={t('gatewayTraffic.find')} value={requestSearch.value}
            onChange={event => { requestSearch.value = event.currentTarget.value }}
            onKeyDown={event => { if (event.key === 'Escape') filterRequest('') }} />
          <InputGroupAddon align="inline-end">
            {!!(requestSearch.value || filters.value.request_id) && <LiquidButton type="button"
              aria-label={t('gatewayTraffic.clearId')} variant="ghost" size="icon-xs" onClick={() => filterRequest('')}>
              <Icon name="x" size="xs" />
            </LiquidButton>}
            <LiquidButton type="submit" size="sm" variant="ghost">{t('admin.receipts.query')}</LiquidButton>
          </InputGroupAddon>
        </InputGroup>
      </form>}
      <ListFilterButton expanded={advanced.value} count={advancedCount.value} onClick={() => { advanced.value = !advanced.value }} />
    </div>
  )

  const summary = () => (
    <>
      <div className="traffic-stats">
        <UsageStatsCards stats={usageStats.value} adminStats={adminUsageStats.value} />
      </div>
      <div className="traffic-trends">
        <ModelDistributionChart modelStats={requestedModelStats.value} upstreamModelStats={upstreamModelStats.value}
          mappingModelStats={mappingModelStats.value} loading={modelStatsLoading.value} showSourceToggle showMetricToggle
          startDate={startDate.value} endDate={endDate.value} filters={breakdownFilters.value}
          source={modelDistributionSource.value} onUpdateSource={(v: ModelDistributionSource) => { modelDistributionSource.value = v }}
          metric={modelDistributionMetric.value} onUpdateMetric={(v: DistributionMetric) => { modelDistributionMetric.value = v }} />
        <TokenUsageTrend trendData={trendData.value} loading={chartsLoading.value} />
      </div>
      <div className="traffic-breakdowns">
        <GroupDistributionChart groupStats={groupStats.value} loading={chartsLoading.value} showMetricToggle
          startDate={startDate.value} endDate={endDate.value} filters={breakdownFilters.value}
          metric={groupDistributionMetric.value} onUpdateMetric={(v: DistributionMetric) => { groupDistributionMetric.value = v }} />
        <EndpointDistributionChart endpointStats={inboundEndpointStats.value} upstreamEndpointStats={upstreamEndpointStats.value}
          endpointPathStats={endpointPathStats.value} loading={endpointStatsLoading.value}
          showSourceToggle showMetricToggle title={t('usage.endpointDistribution')} startDate={startDate.value}
          endDate={endDate.value} filters={breakdownFilters.value}
          source={endpointDistributionSource.value} onUpdateSource={(v: EndpointSource) => { endpointDistributionSource.value = v }}
          metric={endpointDistributionMetric.value} onUpdateMetric={(v: DistributionMetric) => { endpointDistributionMetric.value = v }} />
      </div>
    </>
  )

  const renderToolbar = (rankingControls?: React.ReactNode) => (
    <UsageFilters ref={ctx.attach('usageFiltersRef', usageFiltersRef)} mode={filterMode}
      startDate={startDate.value} endDate={endDate.value} exporting={exporting.value}
      expanded={advanced.value} systemOnly={adminUsageRoleScope.value === 'system'}
      allowCleanup={adminUsageRoleScope.value === 'all' && !filters.value.request_id}
      modelOptions={modelNameOptions.value} apiBasePath={usageApiBasePath.value}
      modelValue={filters.value} onUpdateModelValue={(next: AdminUsageQueryParams) => { filters.value = next }}
      onChange={applyFilters} onCleanup={() => { cleanupVisible.value = true }} onRefresh={refreshData} onReset={resetFilters} onExport={exportToExcel}
      slots={{
        'before-filters': primaryFilters,
        'before-actions': () => section === 'summary' || section === 'records' ? <ReceiptReview /> : null,
        'after-reset': () => <>
          {(section === 'errors' || (section === 'records' && visibleColumns.value.some(col => col.key === 'ip_address'))) && (
            <IpGeoBatchToolbar compact ips={section === 'errors' ? errRows.value.map(row => row.client_ip) : usageLogs.value.map(row => row.ip_address)}
              onFailed={handleIpGeoBatchFailed} />
          )}
          {rankingControls}
          {(section === 'records' || section === 'errors') && columnMenu()}
          {section === 'summary' && <LiquidButton variant="outline" type="button" disabled={exporting.value}
            onClick={exportToExcel}>{t('usage.exportExcel')}</LiquidButton>}
        </>,
      }}
    />
  )

  const renderPagination = () => section === 'records'
    ? <Pagination page={pagination.page} total={pagination.total} pageSize={pagination.page_size}
        onUpdatePage={handlePageChange} onUpdatePageSize={handlePageSizeChange} />
    : <Pagination page={errPage.value} total={errTotal.value} pageSize={errPageSize.value}
        pageSizeOptions={errorSizes.pageSizes}
        onUpdatePage={onErrPage} onUpdatePageSize={onErrPageSize} />

  const loadError = () => (
    <div className="flex items-center gap-2 p-4">
      <p role="alert" className="text-sm text-destructive">{failure.value}</p>
      <LiquidButton size="sm" variant="outline" onClick={refreshData}>{t('common.tryAgain')}</LiquidButton>
    </div>
  )

  return () => (
    <>
      {section === 'records' || section === 'errors' ? (
        <ListPage className="traffic-records" toolbar={renderToolbar()}
          pagination={!failure.value && renderPagination()}>
          {failure.value ? loadError() : <>
            {section === 'records' && (
              <UsageTable flat data={usageLogs.value} loading={loading.value} columns={visibleColumns.value}
                serverSideSort defaultSortKey="created_at" defaultSortOrder="desc" onSort={handleSort}
                costFractionDigits={8} onOpenRequest={(row: AdminUsageLog) => { selectedRequest.value = row }}
                onUserClick={handleUserClick} />
            )}
            {section === 'errors' && (
              <OpsErrorLogTable flat rows={errRows.value} total={errTotal.value} loading={errLoading.value}
                page={errPage.value} pageSize={errPageSize.value} visibleColumnKeys={errVisibleColumnKeys.value}
                userClickable onUserClick={handleUserClick} onOpenErrorDetail={openError} onSort={onErrSort}
                onUpdatePage={onErrPage} onUpdatePageSize={onErrPageSize} />
            )}
          </>}
        </ListPage>
      ) : section === 'ranking' ? (
        <UserTokenRanking ref={ctx.attach('rankingRef', rankingRef)} startDate={startDate.value}
          endDate={endDate.value} filters={breakdownFilters.value} model={filters.value.model}
          onSelectUser={handleRankingSelectUser}
          slots={{ toolbar: ({ controls }: { controls: React.ReactNode }) => renderToolbar(controls) }} />
      ) : (
        <div className="traffic-records page-stack min-w-0">
          <LiquidCard glass={false} className="p-4">{renderToolbar()}</LiquidCard>
          {failure.value && loadError()}
          {summary()}
        </div>
      )}
      {section === 'records' && <UsageCleanupDialog show={cleanupVisible.value} filters={filters.value}
        startDate={startDate.value} endDate={endDate.value} onClose={() => { cleanupVisible.value = false }} />}
      {selectedRequest.value && <TrafficRequestDialog record={selectedRequest.value}
        onClose={() => { selectedRequest.value = null }} />}
      {showErrorModal.value && <OpsErrorDetailModal errorId={selectedErrorId.value} errorType="request"
        show onUpdateShow={(value: boolean) => { showErrorModal.value = value }} />}
      {exportProgress.show && <UsageExportProgress show progress={exportProgress.progress}
        current={exportProgress.current} total={exportProgress.total} estimatedTime={exportProgress.estimatedTime}
        onCancel={cancelExport} />}
      {showBalanceHistoryModal.value && <UserBalanceHistoryModal show user={balanceHistoryUser.value} hideActions
        onClose={() => { showBalanceHistoryModal.value = false; balanceHistoryUser.value = null }} />}
    </>
  )
})
