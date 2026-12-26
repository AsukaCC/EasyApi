import LoadingState from '@/components/common/LoadingState'
import { useInitialLoading, usePageLoading } from '@/composables/usePageLoading'
import { readListPage } from '@/composables/usePageRequest'
import { collectKeyOptions } from '@/utils/pageOptions'
import ColumnPicker from '@/components/common/ColumnPicker'
import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import { computed, onMounted, onUnmounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { keysAPI, usageAPI, userGroupsAPI } from '@/api'
import AppLayout from '@/components/layout/AppLayout'
import { ListFilterButton } from '@/components/layout/ListPage'
import TablePageLayout from '@/components/layout/TablePageLayout'
import IpGeoBatchToolbar from '@/components/common/IpGeoBatchToolbar'
import Pagination from '@/components/common/Pagination'
import Select, { type SelectOption } from '@/components/common/Select'
import DateRangePicker from '@/components/common/DateRangePicker'
import UserUsageSummary from '@/components/user/UserUsageSummary'
import UsageTable from '@/components/admin/usage/UsageTable'
import ModelDistributionChart from '@/components/charts/ModelDistributionChart'
import GroupDistributionChart from '@/components/charts/GroupDistributionChart'
import EndpointDistributionChart from '@/components/charts/EndpointDistributionChart'
import TokenUsageTrend from '@/components/charts/TokenUsageTrend'
import Icon from '@/components/icons/Icon'
import UserErrorRequestsTable from '@/components/user/UserErrorRequestsTable'
import { getPageSizePreferences, getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { formatReasoningEffort } from '@/utils/format'
import { getBillingModeLabel, getDisplayBillingMode as resolveDisplayBillingMode } from '@/utils/billingMode'
import { getUsageServiceTierLabel } from '@/utils/usageServiceTier'
import { resolveUsageRequestType, requestTypeToLegacyStream } from '@/utils/usageRequestType'
import type {
  ApiKey,
  EndpointStat,
  Group,
  GroupStat,
  ModelStat,
  TrendDataPoint,
  UsageLog,
  UsageQueryParams,
  UsageStatsResponse,
  UserErrorRequest,
} from '@/types'
import type { Column } from '@/components/common/types'
import { COMMON_ERROR_STATUS_CODES } from '@/utils/errorBadges'
import './UsageView.css'

import * as ui from '@/ui/view'

export default ui.view('UsageView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  type DistributionMetric = 'tokens' | 'actual_cost'
  type EndpointSource = 'inbound' | 'upstream' | 'path'

  const usageStats = ref<UsageStatsResponse | null>(null)
  const usageLogs = ref<UsageLog[]>([])
  const trendData = ref<TrendDataPoint[]>([])
  const requestedModelStats = ref<ModelStat[]>([])
  const groupStats = ref<GroupStat[]>([])
  const inboundEndpointStats = ref<EndpointStat[]>([])
  const upstreamEndpointStats = ref<EndpointStat[]>([])
  const endpointPathStats = ref<EndpointStat[]>([])

  const loading = ref(true)
  const logsFailed = ref(false)
  const errorRowsFailed = ref(false)
  const chartsLoading = ref(true)
  const chartsFailed = ref(false)
  const endpointStatsLoading = ref(true)
  const initialStatsLoading = useInitialLoading(() => endpointStatsLoading.value)
  usePageLoading(() => endpointStatsLoading.value || chartsLoading.value)
  const exporting = ref(false)
  const errorRows = ref<UserErrorRequest[]>([])
  const errorLoading = ref(true)
  const errorPage = ref(1)
  const errorSizes = getPageSizePreferences(100)
  const errorPageSize = ref(errorSizes.pageSize)
  const errorSortBy = ref('created_at')
  const errorSortOrder = ref<'asc' | 'desc'>('desc')
  const errorTotal = ref(0)
  const errorFilter = ref<{
    model: string | null
    category: string
    api_key_id: string | null
    status_code: number | null
  }>({
    model: '',
    category: '',
    api_key_id: null,
    status_code: null,
  })

  const errorKeyOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('usage.errors.allKeys') },
    ...apiKeys.value.map((k) => ({ value: k.id, label: k.name })),
  ])

  // 模型候选取自当前已加载错误中出现过的模型；creatable 允许输入任意片段做后端模糊。
  const errorModelOptions = computed<SelectOption[]>(() => {
    const seen = new Set<string>()
    const opts: SelectOption[] = []
    for (const r of errorRows.value) {
      if (r.model && !seen.has(r.model)) {
        seen.add(r.model)
        opts.push({ value: r.model, label: r.model })
      }
    }
    return opts
  })

  const errorCategoryCodes = [
    'auth',
    'rate_limit',
    'quota',
    'invalid_request',
    'service_unavailable',
    'upstream',
    'internal',
    'cyber',
  ]

  const errorCategoryOptions = computed<SelectOption[]>(() => [
    { value: '', label: t('usage.errors.allCategories') },
    ...errorCategoryCodes.map((c) => ({ value: c, label: t('usage.errors.categories.' + c) })),
  ])

  // 状态码候选用固定常用列表(与管理端 UsageFilters 共用常量),不受当前页数据限制:
  // 后端 status_code 过滤对全量生效,若只列当前页出现过的码,用户就选不到仅在后续页的码。
  const errorStatusOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('usage.errors.allStatuses') },
    ...COMMON_ERROR_STATUS_CODES.map((c) => ({ value: c, label: String(c) })),
  ])

  const applyErrorFilters = () => {
    errorPage.value = 1
    void loadErrors()
  }

  let abortController: AbortController | null = null
  let chartReqSeq = 0
  let statsReqSeq = 0
  let errorReqSeq = 0

  const formatLocalDate = (date: Date): string => {
    return formatDateValue(date, 'YYYY-MM-DD')
  }

  const getLast24HoursRangeDates = () => {
    const end = new Date()
    const start = new Date(end.getTime() - 24 * 60 * 60 * 1000)
    return { start: formatLocalDate(start), end: formatLocalDate(end) }
  }

  const getGranularityForRange = (start: string, end: string): 'day' | 'hour' => {
    const startTime = new Date(`${start}T00:00:00`).getTime()
    const endTime = new Date(`${end}T00:00:00`).getTime()
    return Math.ceil((endTime - startTime) / (1000 * 60 * 60 * 24)) <= 1 ? 'hour' : 'day'
  }

  const defaultRange = getLast24HoursRangeDates()
  const startDate = ref(defaultRange.start)
  const endDate = ref(defaultRange.end)
  const granularity = ref<'day' | 'hour'>(getGranularityForRange(startDate.value, endDate.value))

  const modelDistributionMetric = ref<DistributionMetric>('tokens')
  const groupDistributionMetric = ref<DistributionMetric>('tokens')
  const endpointDistributionMetric = ref<DistributionMetric>('tokens')
  const endpointDistributionSource = ref<EndpointSource>('inbound')
  const activeTab = ref<'usage' | 'errors'>('usage')
  const errorViewEnabled = computed(
    () => appStore.cachedPublicSettings?.allow_user_view_error_requests ?? false,
  )

  const filters = ref<UsageQueryParams>({
    start_date: startDate.value,
    end_date: endDate.value,
    request_type: undefined,
    native_compaction_v2: null,
    billing_type: null,
    billing_mode: null,
  })

  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
  })
  const sortState = reactive({
    sort_by: 'created_at',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  const granularityOptions = computed<SelectOption[]>(() => [
    { value: 'day', label: t('admin.dashboard.day') },
    { value: 'hour', label: t('admin.dashboard.hour') },
  ])
  const requestTypeOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('admin.usage.allTypes') },
    { value: 'ws_v2', label: t('usage.ws') },
    { value: 'live', label: t('usage.live') },
    { value: 'stream', label: t('usage.stream') },
    { value: 'sync', label: t('usage.sync') },
  ])
  const compactionOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('usage.allCompactionTypes') },
    { value: true, label: t('usage.compactionOnly') },
  ])
  const billingModeOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('admin.usage.allBillingModes') },
    { value: 'token', label: t('admin.usage.billingModeToken') },
    { value: 'per_request', label: t('admin.usage.billingModePerRequest') },
    { value: 'image', label: t('admin.usage.billingModeImage') },
    { value: 'video', label: t('admin.usage.billingModeVideo') },
  ])

  const apiKeys = ref<Pick<ApiKey, 'id' | 'name'>[]>([])
  const groups = ref<Group[]>([])
  const modelOptionValues = ref<string[]>([])

  const apiKeyOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('usage.allApiKeys') },
    ...apiKeys.value.map((key) => ({ value: key.id, label: key.name })),
  ])
  const groupOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('admin.usage.allGroups') },
    ...groups.value.map((group) => ({ value: group.id, label: group.name })),
  ])
  const modelOptions = computed<SelectOption[]>(() => [
    { value: null, label: t('admin.usage.allModels') },
    ...modelOptionValues.value.map((model) => ({ value: model, label: model })),
  ])

  const normalizedFilters = computed<UsageQueryParams>(() => {
    const requestType = filters.value.request_type
    const legacyStream = requestType ? requestTypeToLegacyStream(requestType) : filters.value.stream
    return {
      ...filters.value,
      start_date: startDate.value,
      end_date: endDate.value,
      stream: legacyStream === null ? undefined : legacyStream,
    }
  })

  const buildUsageListParams = (page: number, pageSize: number): UsageQueryParams => ({
    page,
    page_size: pageSize,
    ...normalizedFilters.value,
    sort_by: sortState.sort_by,
    sort_order: sortState.sort_order,
  })

  const loadLogs = async () => {
    abortController?.abort()
    const controller = new AbortController()
    abortController = controller
    loading.value = true
    try {
      const res = await readListPage(pagination.page, next => usageAPI.query(buildUsageListParams(next, pagination.page_size), {
        signal: controller.signal,
      }), () => !controller.signal.aborted)
      if (!controller.signal.aborted) {
        logsFailed.value = false
        pagination.page = res.page
        usageLogs.value = res.items
        pagination.total = res.total
      }
    } catch (error: any) {
      if (controller.signal.aborted || error?.name === 'AbortError' || error?.code === 'ERR_CANCELED') return
      logsFailed.value = true
      usageLogs.value = []
      pagination.total = 0
    } finally {
      if (abortController === controller) loading.value = false
    }
  }

  const loadStats = async () => {
    const seq = ++statsReqSeq
    endpointStatsLoading.value = true
    try {
      const stats = await usageAPI.getStats(normalizedFilters.value)
      if (seq !== statsReqSeq) return
      usageStats.value = stats
      inboundEndpointStats.value = stats.endpoints || []
      upstreamEndpointStats.value = []
      endpointPathStats.value = []
    } catch {
      if (seq !== statsReqSeq) return
      usageStats.value = null
      inboundEndpointStats.value = []
      upstreamEndpointStats.value = []
      endpointPathStats.value = []
    } finally {
      if (seq === statsReqSeq) endpointStatsLoading.value = false
    }
  }

  const loadChartData = async () => {
    const seq = ++chartReqSeq
    chartsLoading.value = true
    try {
      const snapshot = await usageAPI.getDashboardSnapshotV2({
        ...normalizedFilters.value,
        granularity: granularity.value,
        include_trend: true,
        include_model_stats: true,
        include_group_stats: true,
      })
      if (seq !== chartReqSeq) return
      chartsFailed.value = false
      trendData.value = snapshot.trend || []
      groupStats.value = snapshot.groups || []
      requestedModelStats.value = snapshot.models || []
      refreshModelOptions(requestedModelStats.value)
    } catch {
      if (seq !== chartReqSeq) return
      chartsFailed.value = true
      requestedModelStats.value = []
      trendData.value = []
      groupStats.value = []
    } finally {
      if (seq === chartReqSeq) chartsLoading.value = false
    }
  }

  const refreshModelOptions = (models: ModelStat[]) => {
    const current = filters.value.model
    const set = new Set(modelOptionValues.value)
    models.forEach((item) => {
      if (item.model) set.add(item.model)
    })
    if (current) set.add(current)
    modelOptionValues.value = Array.from(set).sort()
  }

  const refreshSummary = () => {
    void loadStats()
    void loadChartData()
  }

  const applyFilters = () => {
    pagination.page = 1
    void loadLogs()
    refreshSummary()
    resetErrorRows()
  }

  const refreshData = () => {
    void loadLogs()
    refreshSummary()
    if (activeTab.value === 'errors') void loadErrors()
  }

  const resetFilters = () => {
    const range = getLast24HoursRangeDates()
    startDate.value = range.start
    endDate.value = range.end
    filters.value = {
      start_date: range.start,
      end_date: range.end,
      request_type: undefined,
      native_compaction_v2: null,
      billing_type: null,
      billing_mode: null,
    }
    granularity.value = getGranularityForRange(range.start, range.end)
    errorFilter.value = { model: '', category: '', api_key_id: null, status_code: null }
    applyFilters()
  }

  const onDateRangeChange = (range: { startDate: string; endDate: string; preset: string | null }) => {
    startDate.value = range.startDate
    endDate.value = range.endDate
    filters.value.start_date = range.startDate
    filters.value.end_date = range.endDate
    granularity.value = getGranularityForRange(range.startDate, range.endDate)
    applyFilters()
  }

  const handlePageChange = (page: number) => {
    pagination.page = page
    void loadLogs()
  }

  const handlePageSizeChange = (pageSize: number) => {
    pagination.page_size = pageSize
    pagination.page = 1
    void loadLogs()
  }

  const handleSort = (key: string, order: 'asc' | 'desc') => {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    void loadLogs()
  }

  const handleIpGeoBatchFailed = () => {
    appStore.showError(t('usage.ipGeo.batchFailed'))
  }

  const getRequestTypeExportText = (log: UsageLog): string => {
    const requestType = resolveUsageRequestType(log)
    if (requestType === 'test') return t('usage.testRequest')
    if (requestType === 'cyber') return 'Cyber'
    if (requestType === 'live') return 'Live'
    if (requestType === 'ws_v2') return 'WS'
    if (requestType === 'stream') return 'Stream'
    if (requestType === 'sync') return 'Sync'
    return 'Unknown'
  }

  const getDisplayBillingMode = (
    row: Pick<UsageLog, 'billing_mode' | 'image_count'> | null | undefined,
  ): string | null | undefined => resolveDisplayBillingMode(row)

  const escapeCSVValue = (value: unknown): string => {
    if (value == null) return ''
    const str = String(value)
    const escaped = str.replace(/"/g, '""')
    if (/^[=+\-@\t\r]/.test(str)) return `"\'${escaped}"`
    if (/[,"\n\r]/.test(str)) return `"${escaped}"`
    return str
  }

  const EXPORT_PAGE_SIZE = 1000
  const EXPORT_RATE_LIMIT_MAX_RETRIES = 3
  const EXPORT_RATE_LIMIT_MAX_WAIT_SECONDS = 60

  // 导出逐页请求计入按用户的重查询限流；429 时按 Retry-After 等待后重试同一页。
  const queryExportPage = async (params: UsageQueryParams) => {
    for (let attempt = 0; ; attempt++) {
      try {
        return await usageAPI.query(params)
      } catch (error: any) {
        if (error?.status !== 429 || attempt >= EXPORT_RATE_LIMIT_MAX_RETRIES) throw error
        const waitSeconds = Math.min(
          Math.max(error.retry_after_seconds ?? EXPORT_RATE_LIMIT_MAX_WAIT_SECONDS, 1),
          EXPORT_RATE_LIMIT_MAX_WAIT_SECONDS,
        )
        appStore.showInfo(t('usage.exportRateLimited', { seconds: waitSeconds }))
        await new Promise((resolve) => setTimeout(resolve, waitSeconds * 1000))
      }
    }
  }

  const exportToCSV = async () => {
    if (pagination.total === 0) {
      appStore.showWarning(t('usage.noDataToExport'))
      return
    }
    exporting.value = true
    appStore.showInfo(t('usage.preparingExport'))
    try {
      const allLogs: UsageLog[] = []
      const exportParams = buildUsageListParams(1, EXPORT_PAGE_SIZE)
      const totalPages = Math.ceil(pagination.total / EXPORT_PAGE_SIZE)
      for (let page = 1; page <= totalPages; page++) {
        const response = await queryExportPage({ ...exportParams, page })
        allLogs.push(...response.items)
      }
      if (allLogs.length === 0) {
        appStore.showWarning(t('usage.noDataToExport'))
        return
      }
      const headers = [
        'Time',
        'API Key Name',
        'Model',
        t('usage.requestedReasoningEffort'),
        'Inbound Endpoint',
        'IP Address',
        'Type',
        t('usage.serviceTier'),
        t('usage.nativeCompactionV2'),
        'Billing Mode',
        'Input Tokens',
        'Output Tokens',
        'Cache Read Tokens',
        'Cache Creation Tokens',
        'Rate Multiplier',
        'Billed Points',
        'Upstream Billing (USD)',
        'Standard Cost (USD)',
        'First Token (ms)',
        'Duration (ms)',
      ]
      const rows = allLogs.map((log) =>
        [
          log.created_at,
          log.api_key?.name || '',
          log.model,
          formatReasoningEffort(log.requested_reasoning_effort),
          log.inbound_endpoint || '',
          log.ip_address || '',
          getRequestTypeExportText(log),
          getUsageServiceTierLabel(log.service_tier, t),
          t(log.native_compaction_v2 ? 'common.yes' : 'common.no'),
          getBillingModeLabel(getDisplayBillingMode(log), t),
          log.input_tokens,
          log.output_tokens,
          log.cache_read_tokens,
          log.cache_creation_tokens,
          log.rate_multiplier,
          log.actual_cost.toFixed(8),
          (log.account_billed_points ?? 0).toFixed(8),
          log.total_cost.toFixed(8),
          log.first_token_ms ?? '',
          log.duration_ms ?? '',
        ].map(escapeCSVValue),
      )
      const csvContent = [headers.map(escapeCSVValue).join(','), ...rows.map((row) => row.join(','))].join(
        '\n',
      )
      const blob = new Blob(['\uFEFF' + csvContent], { type: 'text/csv;charset=utf-8;' })
      const url = window.URL.createObjectURL(blob)
      const link = document.createElement('a')
      link.href = url
      link.download = `usage_${exportParams.start_date}_to_${exportParams.end_date}.csv`
      link.click()
      window.URL.revokeObjectURL(url)
      appStore.showSuccess(t('usage.exportSuccess'))
    } catch (error) {
      console.error('CSV Export failed:', error)
      appStore.showError(t('usage.exportFailed'))
    } finally {
      exporting.value = false
    }
  }

  const ALWAYS_VISIBLE = ['created_at']
  const DEFAULT_HIDDEN_COLUMNS = ['user_agent']
  const HIDDEN_COLUMNS_KEY = 'user-usage-hidden-columns'

  const allColumns = computed<Column[]>(() => [
    { key: 'api_key', label: t('usage.apiKeyFilter'), sortable: false },
    { key: 'model', label: t('usage.model'), sortable: true },
    { key: 'reasoning_effort', label: t('usage.requestedReasoningEffort'), sortable: false },
    { key: 'endpoint', label: t('usage.endpoint'), sortable: false },
    { key: 'ip_address', label: 'IP', sortable: false },
    { key: 'group', label: t('admin.usage.group'), sortable: false },
    { key: 'stream', label: t('usage.type'), sortable: false },
    { key: 'billing_mode', label: t('admin.usage.billingMode'), sortable: false },
    { key: 'tokens', label: t('usage.tokens'), sortable: false },
    { key: 'cost', label: t('usage.costWithUpstream'), sortable: false },
    { key: 'latency', label: t('usage.latency'), sortable: false },
    { key: 'created_at', label: t('usage.time'), sortable: true },
    { key: 'user_agent', label: t('usage.userAgent'), sortable: false },
  ])

  const hiddenColumns = reactive<Set<string>>(new Set())
  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => !ALWAYS_VISIBLE.includes(col.key)),
  )
  const visibleColumns = computed(() =>
    allColumns.value.filter((col) => ALWAYS_VISIBLE.includes(col.key) || !hiddenColumns.has(col.key)),
  )
  const isColumnVisible = (key: string) => !hiddenColumns.has(key)
  function rememberColumns(key: string, hidden: Set<string>) {
    try {
      localStorage.setItem(key, JSON.stringify([...hidden]))
    } catch {
      // Keep the current view usable when browser storage is unavailable.
    }
  }
  const toggleColumn = (key: string) => {
    if (hiddenColumns.has(key)) hiddenColumns.delete(key)
    else hiddenColumns.add(key)
    rememberColumns(HIDDEN_COLUMNS_KEY, hiddenColumns)
  }
  const loadSavedColumns = () => {
    try {
      const saved = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      const values = saved ? (JSON.parse(saved) as string[]) : DEFAULT_HIDDEN_COLUMNS
      values.forEach((key) => hiddenColumns.add(key))
    } catch {
      DEFAULT_HIDDEN_COLUMNS.forEach((key) => hiddenColumns.add(key))
    }
  }

  // 错误请求 tab 独立列设置(机制同用量列设置,存储互不影响)
  const ERR_ALWAYS_VISIBLE = ['status', 'created_at']
  const ERR_DEFAULT_HIDDEN_COLUMNS = ['user_agent']
  const ERR_HIDDEN_COLUMNS_KEY = 'user-usage-error-hidden-columns'

  // key 须与 UserErrorRequestsTable 的 allColumns 一致
  const errAllColumns = computed<Column[]>(() => [
    { key: 'key_name', label: t('usage.errors.keyName') },
    { key: 'model', label: t('usage.errors.model') },
    { key: 'endpoint', label: t('usage.errors.endpoint') },
    { key: 'client_ip', label: 'IP' },
    { key: 'group', label: t('admin.usage.group') },
    { key: 'type', label: t('usage.type') },
    { key: 'platform', label: t('usage.errors.platform') },
    { key: 'category', label: t('usage.errors.category') },
    { key: 'status', label: t('usage.errors.status') },
    { key: 'message', label: t('usage.errors.message') },
    { key: 'created_at', label: t('usage.errors.time') },
    { key: 'user_agent', label: t('usage.userAgent') },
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
  const isErrColumnVisible = (key: string) => !errHiddenColumns.has(key)
  const toggleErrColumn = (key: string) => {
    if (errHiddenColumns.has(key)) errHiddenColumns.delete(key)
    else errHiddenColumns.add(key)
    rememberColumns(ERR_HIDDEN_COLUMNS_KEY, errHiddenColumns)
  }
  const loadSavedErrColumns = () => {
    try {
      const saved = localStorage.getItem(ERR_HIDDEN_COLUMNS_KEY)
      const values = saved ? (JSON.parse(saved) as string[]) : ERR_DEFAULT_HIDDEN_COLUMNS
      values.forEach((key) => errHiddenColumns.add(key))
    } catch {
      ERR_DEFAULT_HIDDEN_COLUMNS.forEach((key) => errHiddenColumns.add(key))
    }
  }

  // 列设置下拉按当前 tab 分发
  const currentToggleableColumns = computed(() =>
    activeTab.value === 'errors' ? errToggleableColumns.value : toggleableColumns.value,
  )
  const isCurrentColumnVisible = (key: string) =>
    activeTab.value === 'errors' ? isErrColumnVisible(key) : isColumnVisible(key)
  const toggleCurrentColumn = (key: string) => {
    if (activeTab.value === 'errors') toggleErrColumn(key)
    else toggleColumn(key)
  }

  let disposed = false
  const loadFilterOptions = async () => {
    try {
      await Promise.all([
        collectKeyOptions(keysAPI.list, () => !disposed).then(keys => {
          if (keys && !disposed) apiKeys.value = keys
        }),
        userGroupsAPI.getAvailable().then(available => {
          if (!disposed) groups.value = available
        }),
      ])
    } catch {
      if (!disposed) appStore.showError(t('usage.failedToLoad'))
    }
  }

  const resetErrorRows = () => {
    errorPage.value = 1
    if (activeTab.value === 'errors') {
      void loadErrors()
    } else {
      ++errorReqSeq
      errorRowsFailed.value = false
      errorLoading.value = false
      errorRows.value = []
      errorTotal.value = 0
    }
  }

  const loadErrors = async () => {
    const seq = ++errorReqSeq
    errorLoading.value = true
    try {
      const resp = await readListPage(errorPage.value, next => usageAPI.listMyErrorRequests({
        page: next,
        page_size: errorPageSize.value,
        start_date: startDate.value,
        end_date: endDate.value,
        model: (errorFilter.value.model ?? '').trim() || undefined,
        category: errorFilter.value.category || undefined,
        api_key_id: errorFilter.value.api_key_id ?? undefined,
        status_code: errorFilter.value.status_code ?? undefined,
        sort_by: errorSortBy.value,
        sort_order: errorSortOrder.value,
      }), () => seq === errorReqSeq)
      if (seq !== errorReqSeq) return
      errorRowsFailed.value = false
      errorPage.value = resp.page
      errorRows.value = resp.items
      errorTotal.value = resp.total
    } catch {
      if (seq !== errorReqSeq) return
      errorRowsFailed.value = true
      errorRows.value = []
      errorTotal.value = 0
    } finally {
      if (seq === errorReqSeq) errorLoading.value = false
    }
  }

  const onErrorSort = (sortBy: string, sortOrder: 'asc' | 'desc') => {
    errorSortBy.value = sortBy
    errorSortOrder.value = sortOrder
    errorPage.value = 1
    void loadErrors()
  }

  const onErrorPage = (page: number) => {
    errorPage.value = page
    void loadErrors()
  }

  const onErrorPageSize = (pageSize: number) => {
    errorPageSize.value = pageSize
    errorPage.value = 1
    void loadErrors()
  }

  const switchToErrors = () => {
    activeTab.value = 'errors'
    if (errorRows.value.length === 0) void loadErrors()
  }

  onMounted(() => {
    loadSavedColumns()
    loadSavedErrColumns()
    void loadFilterOptions()
    refreshData()
  })

  onUnmounted(() => {
    disposed = true
    ++errorReqSeq
    ++statsReqSeq
    ++chartReqSeq
    abortController?.abort()
  })

  const reports = [
    ['trend', 'dashboard.tokenUsageTrend'],
    ['models', 'dashboard.modelDistribution'],
    ['groups', 'dashboard.groupDistribution'],
    ['endpoints', 'usage.endpointDistribution'],
  ] as const
  const report = ref<(typeof reports)[number][0] | null>(null)
  const expanded = ref(false)
  const extraCount = computed(() => {
    const fields = activeTab.value === 'errors'
      ? [errorFilter.value.category, errorFilter.value.status_code]
      : [filters.value.group_id, filters.value.request_type, filters.value.native_compaction_v2, filters.value.billing_mode]
    return fields.filter(v => v != null && v !== '').length
  })

  const $ = ui.bindings({
    usageStats,
    endpointStatsLoading,
    t,
    onDateRangeChange,
    startDate,
    endDate,
    granularityOptions,
    loadChartData,
    granularity,
    requestedModelStats,
    modelDistributionMetric,
    groupStats,
    chartsLoading,
    groupDistributionMetric,
    inboundEndpointStats,
    upstreamEndpointStats,
    endpointPathStats,
    endpointDistributionSource,
    endpointDistributionMetric,
    trendData,
    errorKeyOptions,
    applyErrorFilters,
    errorFilter,
    errorModelOptions,
    errorCategoryOptions,
    errorStatusOptions,
    activeTab,
    apiKeyOptions,
    applyFilters,
    filters,
    modelOptions,
    groupOptions,
    requestTypeOptions,
    compactionOptions,
    billingModeOptions,
    refreshData,
    errorLoading,
    loading,
    resetFilters,
    currentToggleableColumns,
    toggleCurrentColumn,
    isCurrentColumnVisible,
    exportToCSV,
    exporting,
    switchToErrors,
    errorViewEnabled,
    usageLogs,
    visibleColumns,
    handleSort,
    handleIpGeoBatchFailed,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    errorRows,
    errorTotal,
    errorPage,
    errorPageSize,
    errVisibleColumnKeys,
    onErrorSort,
    onErrorPage,
    onErrorPageSize,
  })
  const renderFilters = () => (
    <div className="usage-filters">
      {$.errorViewEnabled && (
        <div className="usage-filters__tabs">
          <LiquidButton type="button" size="sm" variant={$.activeTab === 'usage' ? 'secondary' : 'ghost'}
            aria-pressed={$.activeTab === 'usage'} onClick={() => { $.activeTab = 'usage' }}>
            {t('usage.tabs.usage')}
          </LiquidButton>
          <LiquidButton type="button" size="sm" variant={$.activeTab === 'errors' ? 'secondary' : 'ghost'}
            aria-pressed={$.activeTab === 'errors'} onClick={$.switchToErrors}>{t('usage.tabs.errors')}</LiquidButton>
        </div>
      )}
      <DateRangePicker startDate={$.startDate} endDate={$.endDate} onChange={$.onDateRangeChange}
        onUpdateStartDate={(date: string) => { $.startDate = date }}
        onUpdateEndDate={(date: string) => { $.endDate = date }} />
      {$.activeTab === 'errors' ? (
        <>
          <Select ariaLabel={t('usage.errors.keyName')} options={$.errorKeyOptions} searchable modelValue={$.errorFilter.api_key_id}
            onUpdateModelValue={(value: string | null) => { $.errorFilter.api_key_id = value }} onChange={$.applyErrorFilters} />
          <Select ariaLabel={t('usage.errors.model')} options={$.errorModelOptions} modelValue={$.errorFilter.model}
            searchable creatable clearable placeholder={t('usage.errors.modelPlaceholder')}
            onUpdateModelValue={(value: string) => { $.errorFilter.model = value }} onChange={$.applyErrorFilters} />
        </>
      ) : (
        <>
          <Select ariaLabel={t('usage.apiKeyFilter')} options={$.apiKeyOptions} searchable modelValue={$.filters.api_key_id}
            onUpdateModelValue={(value: string | undefined) => { $.filters.api_key_id = value }} onChange={$.applyFilters} />
          <Select ariaLabel={t('usage.model')} options={$.modelOptions} modelValue={$.filters.model} searchable
            onUpdateModelValue={(value: string | undefined) => { $.filters.model = value }} onChange={$.applyFilters} />
        </>
      )}
      <ListFilterButton expanded={expanded.value} count={extraCount.value} onClick={() => { expanded.value = !expanded.value }} />
    </div>
  )

  const renderExtra = () => expanded.value && (
    <div className="usage-filters usage-filters--extra">
      {$.activeTab === 'errors' ? (
        <>
          <Select ariaLabel={t('usage.errors.category')} options={$.errorCategoryOptions} modelValue={$.errorFilter.category}
            onUpdateModelValue={(v: string) => { $.errorFilter.category = v }} onChange={$.applyErrorFilters} />
          <Select ariaLabel={t('usage.errors.status')} options={$.errorStatusOptions} modelValue={$.errorFilter.status_code}
            onUpdateModelValue={(v: number | null) => { $.errorFilter.status_code = v }} onChange={$.applyErrorFilters} />
        </>
      ) : (
        <>
          <Select ariaLabel={t('admin.usage.group')} options={$.groupOptions} modelValue={$.filters.group_id} searchable
            onUpdateModelValue={(v: string | undefined) => { $.filters.group_id = v }} onChange={$.applyFilters} />
          <Select ariaLabel={t('usage.type')} options={$.requestTypeOptions} modelValue={$.filters.request_type}
            onUpdateModelValue={(v: UsageQueryParams['request_type']) => { $.filters.request_type = v }} onChange={$.applyFilters} />
          <Select ariaLabel={t('usage.compactionFilter')} options={$.compactionOptions} modelValue={$.filters.native_compaction_v2}
            onUpdateModelValue={(v: boolean | null) => { $.filters.native_compaction_v2 = v }} onChange={$.applyFilters} />
          <Select ariaLabel={t('admin.usage.billingMode')} options={$.billingModeOptions} modelValue={$.filters.billing_mode}
            onUpdateModelValue={(v: string | null) => { $.filters.billing_mode = v }} onChange={$.applyFilters} />
        </>
      )}
    </div>
  )

  const renderActions = () => (
    <>
      <LiquidButton type="button" variant="outline" size="icon-sm" onClick={$.refreshData}
        aria-label={t('common.refresh')} title={t('common.refresh')} disabled={$.activeTab === 'errors' ? $.errorLoading : $.loading}>
        <Icon name="refresh" size="sm" />
      </LiquidButton>
      <LiquidButton type="button" variant="outline" onClick={$.resetFilters}>{t('common.reset')}</LiquidButton>
      {($.activeTab === 'errors' || $.visibleColumns.some(col => col.key === 'ip_address')) && (
        <IpGeoBatchToolbar compact ips={$.activeTab === 'errors' ? $.errorRows.map(row => row.client_ip) : $.usageLogs.map(row => row.ip_address)}
          onFailed={$.handleIpGeoBatchFailed} />
      )}
      <ColumnPicker columns={$.currentToggleableColumns} isVisible={$.isCurrentColumnVisible} onToggle={$.toggleCurrentColumn} />
      {$.activeTab === 'usage' && <LiquidButton type="button" disabled={$.exporting} onClick={$.exportToCSV}
        aria-label={t($.exporting ? 'usage.exporting' : 'usage.exportCsv')} title={t('usage.exportCsv')} className="max-[400px]:px-2">
        <Icon name="download" size="sm" className="min-[401px]:hidden" />
        <span className="max-[400px]:hidden">{t($.exporting ? 'usage.exporting' : 'usage.exportCsv')}</span>
      </LiquidButton>}
    </>
  )

  const renderRetry = (retry: () => Promise<void>, pending: boolean, message = t('usage.failedToLoad')) => (
    <div className="flex min-h-20 flex-1 items-center justify-center gap-3 text-sm text-muted-foreground">
      <span role="status">{message}</span>
      <LiquidButton variant="outline" size="sm" loading={pending} disabled={pending} onClick={retry}>
        {t('common.retry')}
      </LiquidButton>
    </div>
  )

  const renderSummary = () => {
    if ($.activeTab !== 'usage') return null
    const selected = report.value
    return (
      <section className="usage-report space-y-2" aria-label={t('usage.statistics')}
        aria-busy={$.endpointStatsLoading || $.chartsLoading || undefined}>
        {$.usageStats ? (
          <UserUsageSummary stats={$.usageStats} />
        ) : initialStatsLoading.value ? (
          <div className="flex min-h-20 items-center justify-center"><LoadingState variant="inline" /></div>
        ) : renderRetry(loadStats, $.endpointStatsLoading)}
        <div className="grid grid-cols-2 items-center gap-1 sm:flex sm:flex-wrap">
          {reports.map(([key, label]) => (
            <LiquidButton type="button" key={key} size="sm" variant={selected === key ? 'secondary' : 'ghost'}
              className="min-w-0 whitespace-normal text-xs" aria-expanded={selected === key} aria-controls="usage-chart"
              onClick={() => { report.value = selected === key ? null : key }}>
              {t(label)}
              <Icon name={selected === key ? 'chevronUp' : 'chevronDown'} size="xs" />
            </LiquidButton>
          ))}
          {selected === 'trend' && (
            <div className="col-span-2 ml-auto min-w-28">
              <Select ariaLabel={t('admin.dashboard.granularity')} options={$.granularityOptions} modelValue={$.granularity}
                onUpdateModelValue={(value: 'hour' | 'day') => { $.granularity = value }} onChange={$.loadChartData} />
            </div>
          )}
        </div>
        <div id="usage-chart" hidden={!selected}>
          {selected && selected !== 'endpoints' && chartsFailed.value ? (
            renderRetry(loadChartData, $.chartsLoading)
          ) : (
            <>
              {selected === 'trend' && <TokenUsageTrend trendData={$.trendData} loading={$.chartsLoading} />}
              {selected === 'models' && (
                <ModelDistributionChart modelStats={$.requestedModelStats} loading={$.chartsLoading}
                  showSourceToggle={false} showMetricToggle enableBreakdown={false} showAccountCost={false}
                  startDate={$.startDate} endDate={$.endDate} metric={$.modelDistributionMetric}
                  onUpdateMetric={(value: DistributionMetric) => { $.modelDistributionMetric = value }} />
              )}
              {selected === 'groups' && (
                <GroupDistributionChart groupStats={$.groupStats} loading={$.chartsLoading}
                  showMetricToggle enableBreakdown={false} showAccountCost={false} startDate={$.startDate} endDate={$.endDate}
                  metric={$.groupDistributionMetric} onUpdateMetric={(v: DistributionMetric) => { $.groupDistributionMetric = v }} />
              )}
              {selected === 'endpoints' && ($.endpointStatsLoading || $.usageStats) && (
                <EndpointDistributionChart endpointStats={$.inboundEndpointStats} upstreamEndpointStats={$.upstreamEndpointStats}
                  endpointPathStats={$.endpointPathStats} loading={$.endpointStatsLoading} title={t('usage.endpointDistribution')}
                  showSourceToggle={false} showMetricToggle enableBreakdown={false} startDate={$.startDate} endDate={$.endDate}
                  source={$.endpointDistributionSource} onUpdateSource={(v: EndpointSource) => { $.endpointDistributionSource = v }}
                  metric={$.endpointDistributionMetric} onUpdateMetric={(v: DistributionMetric) => { $.endpointDistributionMetric = v }} />
              )}
            </>
          )}
        </div>
      </section>
    )
  }

  const renderTable = () => {
    if ($.activeTab === 'usage') {
      if (logsFailed.value) return renderRetry(loadLogs, $.loading)
      return (
        <UsageTable flat data={$.usageLogs} loading={$.loading} columns={$.visibleColumns}
          serverSideSort showAccountBilling showUpstreamEndpoint={false} showReasoningMapping={false}
          costFractionDigits={6} defaultSortKey="created_at" defaultSortOrder="desc" onSort={$.handleSort} />
      )
    }
    if (!$.errorViewEnabled) return null
    if (errorRowsFailed.value) return renderRetry(loadErrors, $.errorLoading, t('usage.errors.failedToLoad'))
    return (
      <UserErrorRequestsTable rows={$.errorRows} loading={$.errorLoading} visibleColumnKeys={$.errVisibleColumnKeys}
        onSort={$.onErrorSort} />
    )
  }

  const renderPagination = () => $.activeTab === 'usage' ? (
    <Pagination page={$.pagination.page} total={$.pagination.total} pageSize={$.pagination.page_size}
      onUpdatePage={$.handlePageChange} onUpdatePageSize={$.handlePageSizeChange} />
  ) : $.errorViewEnabled && (
    <Pagination page={$.errorPage} total={$.errorTotal} pageSize={$.errorPageSize} pageSizeOptions={errorSizes.pageSizes}
      onUpdatePage={$.onErrorPage} onUpdatePageSize={$.onErrorPageSize} />
  )

  return () => (
    <AppLayout>
      <TablePageLayout className="usage-page" slots={{
        filters: renderFilters, actions: renderActions, expanded: renderExtra,
        summary: renderSummary, table: renderTable, pagination: renderPagination,
      }} />
    </AppLayout>
  )
})
