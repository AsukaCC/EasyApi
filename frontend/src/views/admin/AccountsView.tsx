import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import { ref, reactive, computed, onMounted, onUnmounted, toRaw, watch } from '@/ui/state'
import { useIntervalFn } from '@/ui/browser'
import { useI18n } from '@/i18n'
import { dayjs } from '@/utils/datetime'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { adminAPI } from '@/api/admin'
import { useTableLoader } from '@/composables/useTableLoader'
import { useSwipeSelect, type SwipeSelectVirtualContext } from '@/composables/useSwipeSelect'
import { useTableSelection } from '@/composables/useTableSelection'
import { useStepUp, isStepUpBlocked, isStepUpCancelled, stepUpBlockReason } from '@/composables/useStepUp'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import HelpTooltip from '@/components/common/HelpTooltip'
import BaseDialog from '@/components/common/BaseDialog'
import AccountLoginFields from '@/components/account/AccountLoginFields'
import Pagination from '@/components/common/Pagination'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import {
  CreateAccountModal,
  EditAccountModal,
  BulkEditAccountModal,
  SyncFromCrsModal,
  TempUnschedStatusModal,
} from '@/components/account'
import AccountTableActions from '@/components/admin/account/AccountTableActions'
import AccountTableFilters from '@/components/admin/account/AccountTableFilters'
import AccountBulkActionsBar from '@/components/admin/account/AccountBulkActionsBar'
import AccountActionMenu from '@/components/admin/account/AccountActionMenu'
import ImportDataModal from '@/components/admin/account/ImportDataModal'
import ReAuthAccountModal from '@/components/admin/account/ReAuthAccountModal'
import AccountTestModal from '@/components/admin/account/AccountTestModal'
import BulkFingerprintModal from '@/components/admin/account/BulkFingerprintModal'
import ModelFingerprintModal from '@/components/admin/account/ModelFingerprintModal'
import ModelFingerprintCell from '@/components/admin/account/ModelFingerprintCell'
import type { ModelFingerprintSnapshot } from '@/api/admin/modelFingerprint'
import AccountStatsModal from '@/components/admin/account/AccountStatsModal'
import ScheduledTestsPanel from '@/components/admin/account/ScheduledTestsPanel'
import type { SelectOption } from '@/components/common/Select'
import AccountStatusIndicator from '@/components/account/AccountStatusIndicator'
import AccountUsageCell from '@/components/account/AccountUsageCell'
import AccountPriorityCell from '@/components/account/AccountPriorityCell'
import AccountTodayStatsCell from '@/components/account/AccountTodayStatsCell'
import AccountGroupsCell from '@/components/account/AccountGroupsCell'
import AccountCapacityCell from '@/components/account/AccountCapacityCell'
import UpstreamBillingRateCell from '@/components/account/UpstreamBillingRateCell'
import PlatformTypeBadge from '@/components/common/PlatformTypeBadge'
import Icon from '@/components/icons/Icon'
import ErrorPassthroughRulesModal from '@/components/admin/ErrorPassthroughRulesModal'
import TLSFingerprintProfilesModal from '@/components/admin/TLSFingerprintProfilesModal'
import { fetchAllAccountIds } from '@/utils/accountSelection'
import { buildOpenAIUsageRefreshKey } from '@/utils/accountUsageRefresh'
import { formatDateTime, formatRelativeTime } from '@/utils/format'
import { proxyExpiryBadgeClass, proxyExpiryLabelKey } from '@/utils/proxyExpiry'
import { extractApiErrorMessage } from '@/utils/apiError'
import { sanitizeUrl } from '@/utils/url'
import { getFloatingPanelPosition } from '@/utils/floatingPanel'
import { formatMultiplier } from '@/utils/formatters'
import type {
  Account,
  AccountPlatform,
  AccountSchedulerGroupScore,
  AccountType,
  AccountUsageInfo,
  Proxy as AccountProxy,
  AdminGroup,
  WindowStats,
  ClaudeModel,
  UpstreamBillingProbeSnapshot,
} from '@/types'
import './AccountsView.css'

import * as ui from '@/ui/view'

export default ui.view('AccountsView', [], [], [], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()

  const proxies = ref<AccountProxy[]>([])
  const groups = ref<AdminGroup[]>([])
  const accountTableRef = ref<HTMLElement | null>(null)
  const dataTableRef = handleRef<React.ComponentRef<typeof DataTable> | null>(null)
  type AccountBulkEditTarget =
    | {
        mode: 'selected'
        accountIds: string[]
        upstreamAccountId?: string
        upstreamAccountType?: AccountType
        upstreamAccountPlatform?: AccountPlatform
        selectedPlatforms: AccountPlatform[]
        selectedTypes: AccountType[]
        selectedTiers: string[]
      }
    | {
        mode: 'filtered'
        filters: {
          platform?: string
          type?: string
          status?: string
          group?: string
          search?: string
          privacy_mode?: string
          expiry_status?: string
          subscription_tier?: string
          sort_by?: string
          sort_order?: AccountSortOrder
        }
        previewCount: number
        upstreamAccountId?: string
        upstreamAccountType?: AccountType
        upstreamAccountPlatform?: AccountPlatform
        selectedPlatforms: AccountPlatform[]
        selectedTypes: AccountType[]
        selectedTiers: string[]
      }
  const selPlatforms = computed<AccountPlatform[]>(() => {
    const platforms = new Set(accounts.value.filter((a) => isSelected(a.id)).map((a) => a.platform))
    return [...platforms]
  })
  const selTypes = computed<AccountType[]>(() => {
    const types = new Set(accounts.value.filter((a) => isSelected(a.id)).map((a) => a.type))
    return [...types]
  })
  const selTiers = computed<string[]>(() => {
    const tiers = new Set(
      accounts.value.filter((a) => isSelected(a.id)).map((a) => a.subscription_tier || ''),
    )
    return [...tiers]
  })
  const showCreate = ref(false)
  const showEdit = ref(false)
  const loginInfoAccount = ref<Account | null>(null)
  const showSync = ref(false)
  const showImportData = ref(false)
  const showExportDataDialog = ref(false)
  const includeProxyOnExport = ref(true)
  const showBulkEdit = ref(false)
  const bulkEditTarget = ref<AccountBulkEditTarget | null>(null)
  const showTempUnsched = ref(false)
  const showDeleteDialog = ref(false)
  const showCreateShadowDialog = ref(false)
  const showReAuth = ref(false)
  const showTest = ref(false)
  const bulkFingerprintTargets = ref<Pick<Account, 'id' | 'name'>[]>([])
  const fingerprintAcc = ref<Account | null>(null)
  const handleFingerprint = (account: Account) => {
    fingerprintAcc.value = account
  }
  const updateFingerprint = (id: string, snapshot: ModelFingerprintSnapshot | null) => {
    const account = accounts.value.find((item) => item.id === id)
    if (account) account.extra = { ...account.extra, model_fingerprint: snapshot }
  }
  const showStats = ref(false)
  const showErrorPassthrough = ref(false)
  const showTLSFingerprintProfiles = ref(false)
  const edAcc = ref<Account | null>(null)
  const tempUnschedAcc = ref<Account | null>(null)
  const deletingAcc = ref<Account | null>(null)
  const creatingShadowAcc = ref<Account | null>(null)
  const reAuthAcc = ref<Account | null>(null)
  const testingAcc = ref<Account | null>(null)
  const statsAcc = ref<Account | null>(null)
  const showSchedulePanel = ref(false)
  const scheduleAcc = ref<Account | null>(null)
  const scheduleModelOptions = ref<SelectOption[]>([])
  const togglingSchedulable = ref<string | null>(null)
  const menu = reactive<{ show: boolean; acc: Account | null; anchorRect: DOMRect | null }>({
    show: false,
    acc: null,
    anchorRect: null,
  })
  const exportingData = ref(false)
  const probingUpstreamBilling = reactive(new Set<string>())
  const upstreamBillingProbeGloballyEnabled = ref<boolean | undefined>(undefined)
  const upstreamBillingNow = ref(Date.now())
  let lastUpstreamBillingSortRefreshMinute = -1
  useIntervalFn(() => {
    upstreamBillingNow.value = Date.now()
  }, 60_000)

  // Account tools dropdown
  const showAccountToolsDropdown = ref(false)
  const accountToolsDropdownRef = ref<HTMLElement | null>(null)
  const accountToolsTriggerRef = ref<HTMLElement | null>(null)
  const accountToolsDropdownPosition = reactive({
    top: null as number | null,
    bottom: null as number | null,
    left: 16,
    width: 320,
    maxHeight: 0,
  })
  const accountToolsDropdownStyle = computed(() => ({
    top: accountToolsDropdownPosition.top == null ? 'auto' : `${accountToolsDropdownPosition.top}px`,
    bottom: accountToolsDropdownPosition.bottom == null ? 'auto' : `${accountToolsDropdownPosition.bottom}px`,
    left: `${accountToolsDropdownPosition.left}px`,
    width: `${accountToolsDropdownPosition.width}px`,
  }))
  const hiddenColumns = reactive<Set<string>>(new Set())
  const DEFAULT_HIDDEN_COLUMNS = [
    'today_stats',
    'proxy',
    'notes',
    'priority',
    'scheduler_score',
    'rate_multiplier',
  ]
  const HIDDEN_COLUMNS_KEY = 'account-hidden-columns'
  // One-time migration: hide scheduler score for existing admins too, because showing it opt-ins to heavy backend scoring.
  const HIDDEN_COLUMNS_VERSION_KEY = 'account-hidden-columns-version'
  const HIDDEN_COLUMNS_CURRENT_VERSION = 'platform-type-split-v1'

  // Sorting settings
  const ACCOUNT_SORT_STORAGE_KEY = 'account-table-sort'
  type AccountSortOrder = 'asc' | 'desc'
  type AccountSortState = {
    sort_by: string
    sort_order: AccountSortOrder
  }
  const ACCOUNT_SORTABLE_KEYS = new Set([
    'id',
    'name',
    'status',
    'schedulable',
    'priority',
    'rate_multiplier',
    'upstream_billing_rate',
    'last_used_at',
    'created_at',
  ])
  const loadInitialAccountSortState = (): AccountSortState => {
    const fallback: AccountSortState = { sort_by: 'name', sort_order: 'asc' }
    try {
      const raw = localStorage.getItem(ACCOUNT_SORT_STORAGE_KEY)
      if (!raw) return fallback
      const parsed = JSON.parse(raw) as { key?: string; order?: string }
      const key = typeof parsed.key === 'string' ? parsed.key : ''
      if (!ACCOUNT_SORTABLE_KEYS.has(key)) return fallback
      return {
        sort_by: key,
        sort_order: parsed.order === 'desc' ? 'desc' : 'asc',
      }
    } catch {
      return fallback
    }
  }
  const sortState = reactive<AccountSortState>(loadInitialAccountSortState())

  // Auto refresh settings
  const showAutoRefreshDropdown = ref(false)
  const autoRefreshDropdownRef = ref<HTMLElement | null>(null)
  const AUTO_REFRESH_STORAGE_KEY = 'account-auto-refresh'
  const autoRefreshIntervals = [5, 10, 15, 30] as const
  const autoRefreshEnabled = ref(false)
  const autoRefreshIntervalSeconds = ref<(typeof autoRefreshIntervals)[number]>(30)
  const autoRefreshCountdown = ref(0)
  const autoRefreshETag = ref<string | null>(null)
  const autoRefreshFetching = ref(false)
  const AUTO_REFRESH_SILENT_WINDOW_MS = 15000
  const autoRefreshSilentUntil = ref(0)
  const hasPendingListSync = ref(false)
  const todayStatsByAccountId = ref<Record<string, WindowStats>>({})
  const todayStatsLoading = ref(false)
  const todayStatsError = ref<string | null>(null)
  const todayStatsReqSeq = ref(0)
  const pendingTodayStatsRefresh = ref(false)
  const usageManualRefreshToken = ref(0)

  const desktopViewportQuery = '(min-width: 768px)'
  const isDesktopViewport = ref(
    typeof window === 'undefined' ? true : window.matchMedia(desktopViewportQuery).matches,
  )
  let desktopViewportMediaQuery: MediaQueryList | null = null
  let desktopViewportListener: ((event: MediaQueryListEvent) => void) | null = null

  const usageBatchByAccountId = ref<Record<string, AccountUsageInfo | null>>({})
  const usageBatchErrorByAccountId = ref<Record<string, string | null>>({})
  const usageBatchLoadingByAccountId = ref<Record<string, boolean>>({})
  const usageBatchRequestTokenByAccountId = ref<Record<string, number>>({})
  const usageBatchCache = new Map<string, { data: AccountUsageInfo; ts: number }>()
  const USAGE_BATCH_CACHE_TTL = 5 * 60 * 1000
  const pendingUsageBatchIds = new Set<string>()
  let usageBatchFlushTimer: ReturnType<typeof setTimeout> | null = null
  let queuedUsageBatchForce = false
  let usageBatchRequestToken = 0

  const buildDefaultTodayStats = (): WindowStats => ({
    requests: 0,
    tokens: 0,
    cost: 0,
    standard_cost: 0,
    user_cost: 0,
  })

  const accountSupportsBatchUsage = (account: Account) =>
    account.platform === 'openai' && account.type === 'oauth'

  const setUsageBatchLoading = (accountID: string, loadingState: boolean) => {
    usageBatchLoadingByAccountId.value = {
      ...usageBatchLoadingByAccountId.value,
      [String(accountID)]: loadingState,
    }
  }

  const setUsageBatchState = (accountID: string, usage: AccountUsageInfo | null, error: string | null) => {
    const key = String(accountID)
    usageBatchByAccountId.value = {
      ...usageBatchByAccountId.value,
      [key]: usage,
    }
    usageBatchErrorByAccountId.value = {
      ...usageBatchErrorByAccountId.value,
      [key]: error,
    }
  }

  const handleAccountUsageLoaded = (accountID: string, usage: AccountUsageInfo) => {
    if (usageBatchByAccountId.value[String(accountID)] === usage) return
    setUsageBatchState(accountID, usage, null)
  }

  const flushQueuedUsageBatch = async () => {
    usageBatchFlushTimer = null
    const accountIDs = Array.from(pendingUsageBatchIds)
    const force = queuedUsageBatchForce
    pendingUsageBatchIds.clear()
    queuedUsageBatchForce = false

    if (accountIDs.length === 0) return

    const requestTokensByAccount = accountIDs.reduce<Record<string, number>>((acc, accountID) => {
      acc[String(accountID)] = usageBatchRequestTokenByAccountId.value[String(accountID)] ?? 0
      return acc
    }, {})

    try {
      const result = await adminAPI.accounts.getBatchUsage(accountIDs, force)

      const usageMap = result.usage ?? {}
      const errorMap = result.errors ?? {}
      const now = Date.now()
      const nextUsage = { ...usageBatchByAccountId.value }
      const nextErrors = { ...usageBatchErrorByAccountId.value }
      const nextLoading = { ...usageBatchLoadingByAccountId.value }

      for (const accountID of accountIDs) {
        const key = String(accountID)
        if ((usageBatchRequestTokenByAccountId.value[key] ?? 0) !== requestTokensByAccount[key]) {
          continue
        }
        const usage = usageMap[key] ?? null
        nextUsage[key] = usage
        nextErrors[key] = errorMap[key] ?? null
        nextLoading[key] = false
        if (usage) {
          usageBatchCache.set(accountID, { data: usage, ts: now })
        } else {
          usageBatchCache.delete(accountID)
        }
      }

      usageBatchByAccountId.value = nextUsage
      usageBatchErrorByAccountId.value = nextErrors
      usageBatchLoadingByAccountId.value = nextLoading
    } catch (error) {
      const nextErrors = { ...usageBatchErrorByAccountId.value }
      const nextLoading = { ...usageBatchLoadingByAccountId.value }
      for (const accountID of accountIDs) {
        const key = String(accountID)
        if ((usageBatchRequestTokenByAccountId.value[key] ?? 0) !== requestTokensByAccount[key]) {
          continue
        }
        nextErrors[key] = 'Failed'
        nextLoading[key] = false
      }
      usageBatchErrorByAccountId.value = nextErrors
      usageBatchLoadingByAccountId.value = nextLoading
      console.error('Failed to load account usage batch:', error)
    }
  }

  const queueBatchedUsage = (account: Account, options?: { force?: boolean }) => {
    if (!isDesktopViewport.value) return
    if (!accountSupportsBatchUsage(account)) return

    const force = options?.force === true
    const cacheKey = account.id
    const key = String(cacheKey)

    if (force) {
      usageBatchCache.delete(cacheKey)
    } else {
      const cached = usageBatchCache.get(cacheKey)
      if (cached && Date.now() - cached.ts < USAGE_BATCH_CACHE_TTL) {
        setUsageBatchState(cacheKey, cached.data, null)
        setUsageBatchLoading(cacheKey, false)
        return
      }
    }

    usageBatchErrorByAccountId.value = {
      ...usageBatchErrorByAccountId.value,
      [key]: null,
    }
    usageBatchRequestTokenByAccountId.value = {
      ...usageBatchRequestTokenByAccountId.value,
      [key]: ++usageBatchRequestToken,
    }
    setUsageBatchLoading(cacheKey, true)
    pendingUsageBatchIds.add(cacheKey)
    queuedUsageBatchForce = queuedUsageBatchForce || force

    if (usageBatchFlushTimer !== null) return
    usageBatchFlushTimer = setTimeout(() => {
      void flushQueuedUsageBatch()
    }, 0)
  }

  const refreshTodayStatsBatch = async () => {
    // Why this checks both columns:
    // - today_stats column shows dedicated today's metrics.
    // - usage column also embeds today's stats for Key/Bedrock rows.
    // So we only skip fetching when BOTH columns are hidden.
    if (hiddenColumns.has('today_stats') && hiddenColumns.has('usage')) {
      todayStatsLoading.value = false
      todayStatsError.value = null
      return
    }

    const accountIDs = accounts.value.map((account) => account.id)
    const reqSeq = ++todayStatsReqSeq.value
    if (accountIDs.length === 0) {
      todayStatsByAccountId.value = {}
      todayStatsError.value = null
      todayStatsLoading.value = false
      return
    }

    todayStatsLoading.value = true
    todayStatsError.value = null

    try {
      const result = await adminAPI.accounts.getBatchTodayStats(accountIDs)
      if (reqSeq !== todayStatsReqSeq.value) return
      const serverStats = result.stats ?? {}
      const nextStats: Record<string, WindowStats> = {}
      for (const accountID of accountIDs) {
        const key = String(accountID)
        nextStats[key] = serverStats[key] ?? buildDefaultTodayStats()
      }
      todayStatsByAccountId.value = nextStats
    } catch (error) {
      if (reqSeq !== todayStatsReqSeq.value) return
      todayStatsError.value = 'Failed'
      console.error('Failed to load account today stats:', error)
    } finally {
      if (reqSeq === todayStatsReqSeq.value) {
        todayStatsLoading.value = false
      }
    }
  }

  const autoRefreshIntervalLabel = (sec: number) => {
    if (sec === 5) return t('admin.accounts.refreshInterval5s')
    if (sec === 10) return t('admin.accounts.refreshInterval10s')
    if (sec === 15) return t('admin.accounts.refreshInterval15s')
    if (sec === 30) return t('admin.accounts.refreshInterval30s')
    return `${sec}s`
  }

  const formatSchedulerScore = (value: unknown): string => {
    const num = Number(value)
    if (!Number.isFinite(num)) return '-'
    return num.toFixed(6).replace(/\.?0+$/, '')
  }

  const formatStickySchedulerScore = (score: AccountSchedulerGroupScore): string => {
    if (!score) return '-'
    if (score.sticky_score_infinity) return '+∞'
    return formatSchedulerScore(score.sticky_score)
  }

  const getSchedulerScoreRows = (account: Account): AccountSchedulerGroupScore[] => {
    const groupRows = Array.isArray(account.scheduler_scores)
      ? account.scheduler_scores.filter((score) => score.group_id != null)
      : []
    if (groupRows.length) return groupRows
    // 未分组账号没有分组维度分数，回退展示后端返回的基础分
    if (account.scheduler_score) {
      return [{ group_id: null, ...account.scheduler_score }]
    }
    return []
  }

  const formatSchedulerScoreGroup = (score: AccountSchedulerGroupScore): string => {
    if ('group_name' in score && score.group_name) return score.group_name
    if ('group_id' in score && score.group_id != null) return `#${score.group_id}`
    return t('admin.accounts.schedulerScore.ungrouped')
  }

  const loadSavedColumns = () => {
    try {
      const saved = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      if (saved) {
        const parsed = JSON.parse(saved) as string[]
        parsed.forEach((key) => {
          hiddenColumns.add(key)
        })
        // Older saved column layouts may have scheduler_score visible; migrate them to the new safe default once.
        if (localStorage.getItem(HIDDEN_COLUMNS_VERSION_KEY) !== HIDDEN_COLUMNS_CURRENT_VERSION) {
          hiddenColumns.add('scheduler_score')
          hiddenColumns.delete('platform_type')
          hiddenColumns.delete('expires_at')
          localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify([...hiddenColumns]))
          localStorage.setItem(HIDDEN_COLUMNS_VERSION_KEY, HIDDEN_COLUMNS_CURRENT_VERSION)
        }
      } else {
        DEFAULT_HIDDEN_COLUMNS.forEach((key) => {
          hiddenColumns.add(key)
        })
        localStorage.setItem(HIDDEN_COLUMNS_VERSION_KEY, HIDDEN_COLUMNS_CURRENT_VERSION)
      }
    } catch (e) {
      console.error('Failed to load saved columns:', e)
      DEFAULT_HIDDEN_COLUMNS.forEach((key) => {
        hiddenColumns.add(key)
      })
    }
  }

  const saveColumnsToStorage = () => {
    try {
      localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify([...hiddenColumns]))
      localStorage.setItem(HIDDEN_COLUMNS_VERSION_KEY, HIDDEN_COLUMNS_CURRENT_VERSION)
    } catch (e) {
      console.error('Failed to save columns:', e)
    }
  }

  const loadSavedAutoRefresh = () => {
    try {
      const saved = localStorage.getItem(AUTO_REFRESH_STORAGE_KEY)
      if (!saved) return
      const parsed = JSON.parse(saved) as { enabled?: boolean; interval_seconds?: number }
      autoRefreshEnabled.value = parsed.enabled === true
      const interval = Number(parsed.interval_seconds)
      if (autoRefreshIntervals.includes(interval as any)) {
        autoRefreshIntervalSeconds.value = interval as any
      }
    } catch (e) {
      console.error('Failed to load saved auto refresh settings:', e)
    }
  }

  const saveAutoRefreshToStorage = () => {
    try {
      localStorage.setItem(
        AUTO_REFRESH_STORAGE_KEY,
        JSON.stringify({
          enabled: autoRefreshEnabled.value,
          interval_seconds: autoRefreshIntervalSeconds.value,
        }),
      )
    } catch (e) {
      console.error('Failed to save auto refresh settings:', e)
    }
  }

  if (typeof window !== 'undefined') {
    loadSavedColumns()
    loadSavedAutoRefresh()
  }

  const setAutoRefreshEnabled = (enabled: boolean) => {
    autoRefreshEnabled.value = enabled
    saveAutoRefreshToStorage()
    if (enabled) {
      autoRefreshCountdown.value = autoRefreshIntervalSeconds.value
      resumeAutoRefresh()
    } else {
      pauseAutoRefresh()
      autoRefreshCountdown.value = 0
    }
  }

  const setAutoRefreshInterval = (seconds: (typeof autoRefreshIntervals)[number]) => {
    autoRefreshIntervalSeconds.value = seconds
    saveAutoRefreshToStorage()
    if (autoRefreshEnabled.value) {
      autoRefreshCountdown.value = seconds
    }
  }

  const toggleColumn = (key: string) => {
    const wasHidden = hiddenColumns.has(key)
    if (hiddenColumns.has(key)) {
      hiddenColumns.delete(key)
    } else {
      hiddenColumns.add(key)
    }
    saveColumnsToStorage()
    if ((key === 'today_stats' || key === 'usage') && wasHidden) {
      refreshTodayStatsBatch().catch((error) => {
        console.error('Failed to load account today stats after showing column:', error)
      })
    }
    if (key === 'scheduler_score') {
      // The server only returns scheduler scores when this column is visible, so reload the current page immediately.
      syncAccountListDerivedParams()
      load().catch((error) => {
        console.error('Failed to reload accounts after toggling scheduler score column:', error)
      })
    }
  }

  const isColumnVisible = (key: string) => !hiddenColumns.has(key)
  const shouldIncludeSchedulerScore = () => isColumnVisible('scheduler_score')
  const syncAccountListDerivedParams = () => {
    // Keep every load path, including auto-refresh and sorting, aligned with the current column visibility.
    const requestParams = params as any
    requestParams.include_scheduler_score = shouldIncludeSchedulerScore() ? '1' : '0'
  }

  const {
    items: accounts,
    loading,
    params,
    pagination,
    load: baseLoad,
    reload: baseReload,
    debouncedReload: baseDebouncedReload,
    handlePageChange: baseHandlePageChange,
    handlePageSizeChange: baseHandlePageSizeChange,
  } = useTableLoader<Account, any>({
    fetchFn: adminAPI.accounts.list,
    initialParams: {
      platform: '',
      type: '',
      status: '',
      privacy_mode: '',
      expiry_status: '',
      subscription_tier: '',
      group: '',
      search: '',
      include_scheduler_score: shouldIncludeSchedulerScore() ? '1' : '0',
      sort_by: sortState.sort_by,
      sort_order: sortState.sort_order,
    },
  })

  const {
    selectedSet,
    selectedIds: selIds,
    allVisibleSelected,
    isSelected,
    setSelectedIds,
    select,
    deselect,
    toggle: toggleSel,
    clear: clearSelectedIds,
    removeMany: removeSelectedAccounts,
    toggleVisible,
    selectVisible: selectCurrentPage,
    batchUpdate,
  } = useTableSelection<Account>({
    rows: accounts,
    getId: (account) => account.id,
  })

  const selectingAllResults = ref(false)
  const selectedAllResultIDs = ref<Set<string> | null>(null)
  const selectionRequestVersion = ref(0)
  const allResultsSelected = computed(() => {
    const snapshot = selectedAllResultIDs.value
    if (!snapshot || snapshot.size === 0 || snapshot.size !== selectedSet.value.size) return false
    return Array.from(snapshot).every((id) => selectedSet.value.has(id))
  })

  const clearSelection = () => {
    selectionRequestVersion.value++
    selectingAllResults.value = false
    selectedAllResultIDs.value = null
    clearSelectedIds()
  }

  const selectPage = () => {
    selectCurrentPage()
  }

  const swipeVirtualContext: SwipeSelectVirtualContext = {
    getVirtualizer: () => dataTableRef.value?.virtualizer ?? null,
    getSortedData: () => dataTableRef.value?.sortedData ?? accounts.value,
    getRowId: (row: any) => row.id,
  }

  useSwipeSelect(
    accountTableRef,
    {
      isSelected,
      select,
      deselect,
      batchUpdate,
    },
    swipeVirtualContext,
  )

  const resetAutoRefreshCache = () => {
    autoRefreshETag.value = null
  }

  const isFirstLoad = ref(true)

  function markUpstreamBillingSortRefresh() {
    if (sortState.sort_by === 'upstream_billing_rate') {
      lastUpstreamBillingSortRefreshMinute = Math.floor(Date.now() / 60_000)
    }
  }

  const load = async () => {
    const requestParams = params as any
    markUpstreamBillingSortRefresh()
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    resetAutoRefreshCache()
    pendingTodayStatsRefresh.value = false
    if (isFirstLoad.value) {
      requestParams.lite = '1'
    }
    await baseLoad()
    if (isFirstLoad.value) {
      isFirstLoad.value = false
      delete requestParams.lite
    }
    await refreshTodayStatsBatch()
  }

  const reload = async () => {
    markUpstreamBillingSortRefresh()
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    resetAutoRefreshCache()
    pendingTodayStatsRefresh.value = false
    await baseReload()
    await refreshTodayStatsBatch()
  }

  const refreshUpstreamBillingSortedList = async (force = false) => {
    if (sortState.sort_by !== 'upstream_billing_rate') return

    const minute = Math.floor(upstreamBillingNow.value / 60_000)
    if (!force && lastUpstreamBillingSortRefreshMinute === minute) return
    lastUpstreamBillingSortRefreshMinute = minute
    try {
      await reload()
    } catch (error) {
      console.error('Failed to refresh upstream billing sort:', error)
    }
  }

  const debouncedReload = () => {
    clearSelection()
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    resetAutoRefreshCache()
    pendingTodayStatsRefresh.value = true
    baseDebouncedReload()
  }

  const handlePageChange = (page: number) => {
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    resetAutoRefreshCache()
    pendingTodayStatsRefresh.value = true
    baseHandlePageChange(page)
  }

  const handlePageSizeChange = (size: number) => {
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    resetAutoRefreshCache()
    pendingTodayStatsRefresh.value = true
    baseHandlePageSizeChange(size)
  }

  const handleSort = (key: string, order: AccountSortOrder) => {
    sortState.sort_by = key
    sortState.sort_order = order
    const requestParams = params as any
    requestParams.sort_by = key
    requestParams.sort_order = order
    syncAccountListDerivedParams()
    pagination.page = 1
    hasPendingListSync.value = false
    resetAutoRefreshCache()
    pendingTodayStatsRefresh.value = true
    load()
  }

  watch(loading, (isLoading, wasLoading) => {
    if (wasLoading && !isLoading) {
      upstreamBillingNow.value = Date.now()
    }
    if (wasLoading && !isLoading && pendingTodayStatsRefresh.value) {
      pendingTodayStatsRefresh.value = false
      refreshTodayStatsBatch().catch((error) => {
        console.error('Failed to refresh account today stats after table load:', error)
      })
    }
  })

  watch(accounts, (rows) => {
    const visibleIDs = new Set(rows.map((row) => String(row.id)))
    usageBatchByAccountId.value = Object.fromEntries(
      Object.entries(usageBatchByAccountId.value).filter(([key]) => visibleIDs.has(key)),
    )
    usageBatchErrorByAccountId.value = Object.fromEntries(
      Object.entries(usageBatchErrorByAccountId.value).filter(([key]) => visibleIDs.has(key)),
    )
    usageBatchLoadingByAccountId.value = Object.fromEntries(
      Object.entries(usageBatchLoadingByAccountId.value).filter(([key]) => visibleIDs.has(key)),
    )
    usageBatchRequestTokenByAccountId.value = Object.fromEntries(
      Object.entries(usageBatchRequestTokenByAccountId.value).filter(([key]) => visibleIDs.has(key)),
    )
  })

  watch(upstreamBillingNow, () => {
    if (sortState.sort_by !== 'upstream_billing_rate' || loading.value) return
    if (typeof document !== 'undefined' && document.hidden) return
    void refreshUpstreamBillingSortedList()
  })

  const isAnyModalOpen = computed(() => {
    return (
      showCreate.value ||
      showEdit.value ||
      showSync.value ||
      showImportData.value ||
      showExportDataDialog.value ||
      showBulkEdit.value ||
      showTempUnsched.value ||
      showDeleteDialog.value ||
      showReAuth.value ||
      showTest.value ||
      bulkFingerprintTargets.value.length > 0 ||
      !!fingerprintAcc.value ||
      showStats.value ||
      showSchedulePanel.value ||
      showErrorPassthrough.value ||
      showTLSFingerprintProfiles.value
    )
  })

  const enterAutoRefreshSilentWindow = () => {
    autoRefreshSilentUntil.value = Date.now() + AUTO_REFRESH_SILENT_WINDOW_MS
    autoRefreshCountdown.value = autoRefreshIntervalSeconds.value
  }

  const inAutoRefreshSilentWindow = () => {
    return Date.now() < autoRefreshSilentUntil.value
  }

  const shouldReplaceAutoRefreshRow = (current: Account, next: Account) => {
    return (
      current.updated_at !== next.updated_at ||
      current.current_concurrency !== next.current_concurrency ||
      current.current_window_cost !== next.current_window_cost ||
      current.active_sessions !== next.active_sessions ||
      current.schedulable !== next.schedulable ||
      current.status !== next.status ||
      current.rate_limit_reset_at !== next.rate_limit_reset_at ||
      current.overload_until !== next.overload_until ||
      current.temp_unschedulable_until !== next.temp_unschedulable_until ||
      buildOpenAIUsageRefreshKey(current) !== buildOpenAIUsageRefreshKey(next)
    )
  }

  const syncAccountRefs = (nextAccount: Account) => {
    if (edAcc.value?.id === nextAccount.id) edAcc.value = nextAccount
    if (reAuthAcc.value?.id === nextAccount.id) reAuthAcc.value = nextAccount
    if (tempUnschedAcc.value?.id === nextAccount.id) tempUnschedAcc.value = nextAccount
    if (deletingAcc.value?.id === nextAccount.id) deletingAcc.value = nextAccount
    if (menu.acc?.id === nextAccount.id) menu.acc = nextAccount
  }

  const mergeAccountsIncrementally = (nextRows: Account[]) => {
    const currentRows = accounts.value
    const currentByID = new Map(currentRows.map((row) => [row.id, row]))
    let changed = nextRows.length !== currentRows.length
    const mergedRows = nextRows.map((nextRow) => {
      const currentRow = currentByID.get(nextRow.id)
      if (!currentRow) {
        changed = true
        return nextRow
      }
      if (shouldReplaceAutoRefreshRow(currentRow, nextRow)) {
        changed = true
        syncAccountRefs(nextRow)
        return nextRow
      }
      return currentRow
    })
    if (!changed) {
      for (let i = 0; i < mergedRows.length; i += 1) {
        if (mergedRows[i].id !== currentRows[i]?.id) {
          changed = true
          break
        }
      }
    }
    if (changed) {
      accounts.value = mergedRows
    }
  }

  const refreshAccountsIncrementally = async () => {
    if (autoRefreshFetching.value) return
    syncAccountListDerivedParams()
    autoRefreshFetching.value = true
    try {
      const result = await adminAPI.accounts.listWithEtag(
        pagination.page,
        pagination.page_size,
        toRaw(params) as {
          platform?: string
          type?: string
          status?: string
          privacy_mode?: string
          expiry_status?: string
          subscription_tier?: string
          group?: string
          search?: string
          sort_by?: string
          sort_order?: AccountSortOrder
        },
        { etag: autoRefreshETag.value },
      )

      if (result.etag) {
        autoRefreshETag.value = result.etag
      }
      if (!result.notModified && result.data) {
        pagination.total = result.data.total || 0
        pagination.pages = result.data.pages || 0
        mergeAccountsIncrementally(result.data.items || [])
        hasPendingListSync.value = false
        markUpstreamBillingSortRefresh()
      }
      upstreamBillingNow.value = Date.now()

      await refreshTodayStatsBatch()
    } catch (error) {
      console.error('Auto refresh failed:', error)
    } finally {
      autoRefreshFetching.value = false
    }
  }

  const handleManualRefresh = async () => {
    await Promise.all([load(), loadUpstreamBillingProbeGlobalState()])
    // Force usage cells to refetch /usage on explicit user refresh.
    usageManualRefreshToken.value += 1
  }

  const loadUpstreamBillingProbeGlobalState = async () => {
    try {
      const settings = await adminAPI.accounts.getUpstreamBillingProbeSettings()
      upstreamBillingProbeGloballyEnabled.value = settings.enabled
    } catch (error) {
      console.error('Failed to load upstream billing probe settings:', error)
    }
  }

  const closeAccountToolsDropdown = () => {
    showAccountToolsDropdown.value = false
  }

  const updateAccountToolsDropdownPosition = () => {
    const trigger = accountToolsTriggerRef.value
    if (!trigger) return

    const position = getFloatingPanelPosition(
      trigger.getBoundingClientRect(),
      document.documentElement.clientWidth || window.innerWidth,
      window.innerHeight,
    )
    Object.assign(accountToolsDropdownPosition, position)
  }

  const toggleAccountToolsDropdown = () => {
    const nextVisible = !showAccountToolsDropdown.value
    showAutoRefreshDropdown.value = false
    if (nextVisible) updateAccountToolsDropdownPosition()
    showAccountToolsDropdown.value = nextVisible
  }

  const openSyncFromCrs = () => {
    closeAccountToolsDropdown()
    showSync.value = true
  }

  const openImportData = () => {
    closeAccountToolsDropdown()
    showImportData.value = true
  }

  const openExportDataDialogFromMenu = () => {
    closeAccountToolsDropdown()
    openExportDataDialog()
  }

  const openErrorPassthrough = () => {
    closeAccountToolsDropdown()
    showErrorPassthrough.value = true
  }

  const openTLSFingerprintProfiles = () => {
    closeAccountToolsDropdown()
    showTLSFingerprintProfiles.value = true
  }

  const syncPendingListChanges = async () => {
    hasPendingListSync.value = false
    await load()
    // Keep behavior consistent with manual refresh.
    usageManualRefreshToken.value += 1
  }

  const { pause: pauseAutoRefresh, resume: resumeAutoRefresh } = useIntervalFn(
    async () => {
      if (!autoRefreshEnabled.value) return
      if (document.hidden) return
      if (loading.value || autoRefreshFetching.value) return
      if (isAnyModalOpen.value) return
      if (menu.show || showAccountToolsDropdown.value || showAutoRefreshDropdown.value) return
      if (inAutoRefreshSilentWindow()) {
        autoRefreshCountdown.value = Math.max(
          0,
          Math.ceil((autoRefreshSilentUntil.value - Date.now()) / 1000),
        )
        return
      }

      if (autoRefreshCountdown.value <= 0) {
        autoRefreshCountdown.value = autoRefreshIntervalSeconds.value
        await refreshAccountsIncrementally()
        return
      }

      autoRefreshCountdown.value -= 1
    },
    1000,
    { immediate: false },
  )

  function firstNonBlankString(...values: unknown[]): string | undefined {
    return values.find((value): value is string => typeof value === 'string' && value.trim().length > 0)
  }

  function getAccountPlanType(row: any): string | undefined {
    if (row?.platform !== 'openai') return undefined
    return firstNonBlankString(row.credentials?.plan_type, row.parent_plan_type)
  }

  function getOpenAIAuthMode(row: any): string | undefined {
    if (!row || row.platform !== 'openai' || row.type !== 'oauth') return undefined
    const authMode = row.credentials?.auth_mode
    return typeof authMode === 'string' && authMode.trim() ? authMode : undefined
  }

  // 账号显示邮箱:优先账号自身(extra/credentials),影子账号回退母账号 parent_email。
  // 供名称单元格 v-if/标题/文本三处共用,避免同一回退链在模板里重复三次。
  function accountDisplayEmail(row: any): string {
    return row.extra?.email_address || row.extra?.email || row.credentials?.email || row.parent_email || ''
  }

  function accountHomepageUrl(row: Account): string {
    if (row.type !== 'apikey' || typeof row.credentials?.base_url !== 'string') return ''
    const baseUrl = sanitizeUrl(row.credentials.base_url)
    return baseUrl ? new URL(baseUrl).origin : ''
  }

  type OpenAICompactBadgeState = 'active' | 'blocked' | 'auto'

  function getOpenAICompactState(row: any): OpenAICompactBadgeState | null {
    if (row.platform !== 'openai' || (row.type !== 'oauth' && row.type !== 'apikey')) return null
    const extra = row.extra as Record<string, unknown> | undefined
    const mode = typeof extra?.openai_compact_mode === 'string' ? extra.openai_compact_mode : 'auto'
    if (mode === 'force_on') return 'active'
    if (mode === 'force_off') return 'blocked'
    if (typeof extra?.openai_compact_supported === 'boolean') {
      return extra.openai_compact_supported ? 'active' : 'blocked'
    }
    return 'auto'
  }

  function getOpenAICompactMeta(row: any): { label: string; className: string; dotClass: string } | null {
    const state = getOpenAICompactState(row)
    if (!state) return null
    switch (state) {
      case 'active':
        return {
          label: t('admin.accounts.openai.compactSupported'),
          className: 'views-admin-accounts-view__state-2',
          dotClass: 'views-admin-accounts-view__state-3',
        }
      case 'blocked':
        return {
          label: t('admin.accounts.openai.compactUnsupported'),
          className: 'views-admin-accounts-view__state-4',
          dotClass: 'views-admin-accounts-view__state-5',
        }
      case 'auto':
        return {
          label: t('admin.accounts.openai.compactAuto'),
          className: 'views-admin-accounts-view__state-6',
          dotClass: 'views-admin-accounts-view__state-7',
        }
    }
  }

  function getOpenAICompactTitle(row: any): string {
    const extra = row.extra as Record<string, unknown> | undefined
    const checkedAt =
      typeof extra?.openai_compact_checked_at === 'string' ? extra.openai_compact_checked_at : ''
    const label = getOpenAICompactMeta(row)?.label || ''
    if (!checkedAt) return label
    return `${label} | ${t('admin.accounts.openai.compactLastChecked')}: ${formatDateTime(new Date(checkedAt))}`
  }

  // All available columns
  const allColumns = computed(() => {
    const c = [
      { key: 'select', label: '', sortable: false },
      { key: 'name', label: t('admin.accounts.columns.name'), sortable: true },
      { key: 'id', label: t('admin.accounts.columns.id'), sortable: true },
      { key: 'platform', label: t('admin.accounts.columns.platform'), sortable: false },
      { key: 'type', label: t('admin.accounts.columns.type'), sortable: false },
      { key: 'subscription_tier', label: t('admin.accounts.columns.subscriptionTier'), sortable: false },
      { key: 'capacity', label: t('admin.accounts.columns.capacity'), sortable: false },
      { key: 'status', label: t('admin.accounts.columns.status'), sortable: true },
      {
        key: 'model_fingerprint',
        label: t('admin.accounts.fingerprint.attribution'),
        sortable: false,
        width: '180px',
        maxWidth: '180px',
      },
      { key: 'schedulable', label: t('admin.accounts.columns.schedulable'), sortable: true },
      { key: 'today_stats', label: t('admin.accounts.columns.todayStats'), sortable: false },
    ]
    if (!authStore.isSimpleMode) {
      c.push({ key: 'groups', label: t('admin.accounts.columns.groups'), sortable: false })
    }
    c.push({ key: 'usage', label: t('admin.accounts.columns.usageWindows'), sortable: false })
    c.push(
      { key: 'proxy', label: t('admin.accounts.columns.proxy'), sortable: false },
      { key: 'priority', label: t('admin.accounts.columns.priority'), sortable: true },
      { key: 'scheduler_score', label: t('admin.accounts.columns.schedulerScore'), sortable: false },
      { key: 'rate_multiplier', label: t('admin.accounts.columns.billingRateMultiplier'), sortable: true },
      {
        key: 'upstream_billing_rate',
        label: t('admin.accounts.columns.upstreamBillingRate'),
        sortable: true,
      },
      { key: 'last_used_at', label: t('admin.accounts.columns.lastUsed'), sortable: true },
      { key: 'created_at', label: t('admin.accounts.columns.createdAt'), sortable: true },
      { key: 'notes', label: t('admin.accounts.columns.notes'), sortable: false },
      { key: 'actions', label: t('admin.accounts.columns.actions'), sortable: false },
    )
    return c
  })

  // Columns that can be toggled (exclude select, name, and actions)
  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => col.key !== 'select' && col.key !== 'name' && col.key !== 'actions'),
  )

  // Filtered columns based on visibility
  const cols = computed(() =>
    allColumns.value.filter(
      (col) =>
        col.key === 'select' || col.key === 'name' || col.key === 'actions' || !hiddenColumns.has(col.key),
    ),
  )

  const handleEdit = (a: Account) => {
    edAcc.value = a
    showEdit.value = true
  }
  const openMenu = (a: Account, e: MouseEvent) => {
    menu.acc = a
    const target = e.currentTarget as HTMLElement
    menu.anchorRect = target.getBoundingClientRect()
    menu.show = true
  }
  const toggleSelectAllVisible = (event: Event) => {
    const target = event.target as HTMLInputElement
    toggleVisible(target.checked)
  }
  const handleBulkDelete = async () => {
    const accountIds = [...selIds.value]
    if (!confirm(t('admin.accounts.bulkActions.confirmDelete', { count: accountIds.length }))) return
    try {
      const result = await adminAPI.accounts.batchDelete(accountIds)
      if (result.failed > 0) {
        appStore.showError(
          t('admin.accounts.bulkActions.partialSuccess', {
            success: result.success,
            failed: result.failed,
          }),
        )
        setSelectedIds(result.failed_ids?.length ? result.failed_ids : accountIds)
      } else {
        appStore.showSuccess(t('admin.accounts.bulkActions.deleteSuccess', { count: result.success }))
        clearSelection()
      }
      await reload()
    } catch (error) {
      console.error('Failed to bulk delete accounts:', error)
      appStore.showError(String(error))
    }
  }
  const handleBulkResetStatus = async () => {
    if (!confirm(t('common.confirm'))) return
    try {
      const result = await adminAPI.accounts.batchClearError(selIds.value)
      if (result.failed > 0) {
        appStore.showError(
          t('admin.accounts.bulkActions.partialSuccess', { success: result.success, failed: result.failed }),
        )
      } else {
        appStore.showSuccess(t('admin.accounts.bulkActions.resetStatusSuccess', { count: result.success }))
        clearSelection()
      }
      reload()
    } catch (error) {
      console.error('Failed to bulk reset status:', error)
      appStore.showError(String(error))
    }
  }
  const handleBulkRefreshToken = async () => {
    if (!confirm(t('common.confirm'))) return
    const accountIds = [...selIds.value]
    try {
      const result = await adminAPI.accounts.batchRefresh(accountIds)
      if (result.failed > 0) {
        appStore.showError(
          t('admin.accounts.bulkActions.partialSuccess', { success: result.success, failed: result.failed }),
        )
        const failedIds = result.errors?.map((error) => error.account_id) ?? []
        setSelectedIds(failedIds.length > 0 ? failedIds : accountIds)
      } else {
        appStore.showSuccess(t('admin.accounts.bulkActions.refreshTokenSuccess', { count: result.success }))
        clearSelection()
      }
      reload()
    } catch (error) {
      console.error('Failed to bulk refresh token:', error)
      appStore.showError(String(error))
    }
  }
  const handleBulkProbeUpstreamBilling = async () => {
    const accountIDs = [...selIds.value]
    if (accountIDs.length === 0) {
      appStore.showError(t('admin.accounts.upstreamBilling.noEligibleAccounts'))
      return
    }
    if (accountIDs.length > 20) {
      appStore.showError(t('admin.accounts.upstreamBilling.batchLimit'))
      return
    }
    accountIDs.forEach((id) => probingUpstreamBilling.add(id))
    try {
      const results = await adminAPI.accounts.probeUpstreamBillingBatch(accountIDs)
      let patched = false
      results.forEach((result) => {
        if (result.snapshot) {
          patchUpstreamBillingSnapshot(result.account_id, result.snapshot)
          patched = true
        }
      })
      if (patched) await refreshAccountsAfterUpstreamBillingProbe()
      const failed = results.filter((result) => result.error).length
      if (failed > 0) {
        appStore.showError(
          t('admin.accounts.upstreamBilling.batchPartial', { success: results.length - failed, failed }),
        )
      } else {
        appStore.showSuccess(t('admin.accounts.upstreamBilling.batchCompleted', { count: results.length }))
      }
    } catch (error) {
      console.error('Failed to probe upstream billing in batch:', error)
      appStore.showError(extractApiErrorMessage(error, t('admin.accounts.upstreamBilling.probeFailed')))
    } finally {
      accountIDs.forEach((id) => probingUpstreamBilling.delete(id))
    }
  }
  const updateSchedulableInList = (accountIds: string[], schedulable: boolean) => {
    if (accountIds.length === 0) return
    const idSet = new Set(accountIds)
    accounts.value = accounts.value.map((account) =>
      idSet.has(account.id) ? { ...account, schedulable } : account,
    )
  }
  const normalizeBulkSchedulableResult = (
    result: {
      success?: number
      failed?: number
      success_ids?: string[]
      failed_ids?: string[]
      results?: Array<{ account_id: string; success: boolean }>
    },
    accountIds: string[],
  ) => {
    const responseSuccessIds = Array.isArray(result.success_ids) ? result.success_ids : []
    const responseFailedIds = Array.isArray(result.failed_ids) ? result.failed_ids : []
    if (responseSuccessIds.length > 0 || responseFailedIds.length > 0) {
      return {
        successIds: responseSuccessIds,
        failedIds: responseFailedIds,
        successCount: typeof result.success === 'number' ? result.success : responseSuccessIds.length,
        failedCount: typeof result.failed === 'number' ? result.failed : responseFailedIds.length,
        hasIds: true,
        hasCounts: true,
      }
    }

    const results = Array.isArray(result.results) ? result.results : []
    if (results.length > 0) {
      const successIds = results.filter((item) => item.success).map((item) => item.account_id)
      const failedIds = results.filter((item) => !item.success).map((item) => item.account_id)
      return {
        successIds,
        failedIds,
        successCount: typeof result.success === 'number' ? result.success : successIds.length,
        failedCount: typeof result.failed === 'number' ? result.failed : failedIds.length,
        hasIds: true,
        hasCounts: true,
      }
    }

    const hasExplicitCounts = typeof result.success === 'number' || typeof result.failed === 'number'
    const successCount = typeof result.success === 'number' ? result.success : 0
    const failedCount = typeof result.failed === 'number' ? result.failed : 0
    if (
      hasExplicitCounts &&
      failedCount === 0 &&
      successCount === accountIds.length &&
      accountIds.length > 0
    ) {
      return {
        successIds: accountIds,
        failedIds: [],
        successCount,
        failedCount,
        hasIds: true,
        hasCounts: true,
      }
    }

    return {
      successIds: [],
      failedIds: [],
      successCount,
      failedCount,
      hasIds: false,
      hasCounts: hasExplicitCounts,
    }
  }
  const handleBulkToggleSchedulable = async (schedulable: boolean) => {
    const accountIds = [...selIds.value]
    try {
      const result = await adminAPI.accounts.bulkUpdate(accountIds, { schedulable })
      const { successIds, failedIds, successCount, failedCount, hasIds, hasCounts } =
        normalizeBulkSchedulableResult(result, accountIds)
      if (!hasIds && !hasCounts) {
        appStore.showError(t('admin.accounts.bulkSchedulableResultUnknown'))
        setSelectedIds(accountIds)
        load().catch((error) => {
          console.error('Failed to refresh accounts:', error)
        })
        return
      }
      if (successIds.length > 0) {
        updateSchedulableInList(successIds, schedulable)
      }
      if (successCount > 0 && failedCount === 0) {
        const message = schedulable
          ? t('admin.accounts.bulkSchedulableEnabled', { count: successCount })
          : t('admin.accounts.bulkSchedulableDisabled', { count: successCount })
        appStore.showSuccess(message)
      }
      if (failedCount > 0) {
        const message =
          hasCounts || hasIds
            ? t('admin.accounts.bulkSchedulablePartial', { success: successCount, failed: failedCount })
            : t('admin.accounts.bulkSchedulableResultUnknown')
        appStore.showError(message)
        setSelectedIds(failedIds.length > 0 ? failedIds : accountIds)
      } else {
        if (hasIds) clearSelection()
        else setSelectedIds(accountIds)
      }
    } catch (error) {
      console.error('Failed to bulk toggle schedulable:', error)
      appStore.showError(t('common.error'))
    }
  }
  const buildBulkEditFilterSnapshot = () => {
    const rawParams = toRaw(params) as Record<string, unknown>
    const sortOrder: AccountSortOrder = rawParams.sort_order === 'desc' ? 'desc' : 'asc'
    return {
      platform: typeof rawParams.platform === 'string' ? rawParams.platform : '',
      type: typeof rawParams.type === 'string' ? rawParams.type : '',
      status: typeof rawParams.status === 'string' ? rawParams.status : '',
      group: typeof rawParams.group === 'string' ? rawParams.group : '',
      search: typeof rawParams.search === 'string' ? rawParams.search : '',
      privacy_mode: typeof rawParams.privacy_mode === 'string' ? rawParams.privacy_mode : '',
      expiry_status: typeof rawParams.expiry_status === 'string' ? rawParams.expiry_status : '',
      subscription_tier: typeof rawParams.subscription_tier === 'string' ? rawParams.subscription_tier : '',
      sort_by: typeof rawParams.sort_by === 'string' ? rawParams.sort_by : '',
      sort_order: sortOrder,
    }
  }

  // Keep labels for off-page selections without retaining account credentials.
  let selectedNames = new Map<string, string>()
  watch([selIds, accounts], ([ids, rows]) => {
    const names = new Map<string, string>()
    for (const id of ids) names.set(id, selectedNames.get(id) || id)
    for (const row of rows) if (names.has(row.id)) names.set(row.id, row.name)
    selectedNames = names
  })
  const openBulkFingerprint = () => {
    bulkFingerprintTargets.value = selIds.value.map((id) => ({ id, name: selectedNames.get(id) || id }))
  }

  const handleSelectAllResults = async () => {
    if (selectingAllResults.value || pagination.total === 0) return

    const requestVersion = ++selectionRequestVersion.value
    const filters = buildBulkEditFilterSnapshot()
    selectingAllResults.value = true
    try {
      const names = new Map<string, string>()
      const ids = await fetchAllAccountIds(async (page, pageSize, requestFilters) => {
        const result = await adminAPI.accounts.list(page, pageSize, requestFilters)
        for (const row of result.items) names.set(row.id, row.name)
        return result
      }, filters)
      if (requestVersion !== selectionRequestVersion.value) return

      selectedNames = names
      setSelectedIds(ids)
      selectedAllResultIDs.value = new Set(ids)
    } catch (error) {
      if (requestVersion !== selectionRequestVersion.value) return
      console.error('Failed to select all account results:', error)
      appStore.showError(t('admin.accounts.bulkActions.selectAllFailed'))
    } finally {
      if (requestVersion === selectionRequestVersion.value) {
        selectingAllResults.value = false
      }
    }
  }

  const collectSelectionMetadata = (rows: Account[]) => {
    const selectedPlatforms = Array.from(new Set(rows.map((account) => account.platform)))
    const selectedTypes = Array.from(new Set(rows.map((account) => account.type)))
    const selectedTiers = Array.from(new Set(rows.map((account) => account.subscription_tier || '')))
    return { selectedPlatforms, selectedTypes, selectedTiers }
  }

  const openBulkEditSelected = () => {
    const upstreamAccount = accounts.value.find((account) => account.id === selIds.value[0])
    bulkEditTarget.value = {
      mode: 'selected',
      accountIds: [...selIds.value],
      upstreamAccountId: selIds.value[0],
      upstreamAccountType: upstreamAccount?.type,
      upstreamAccountPlatform: upstreamAccount?.platform,
      selectedPlatforms: [...selPlatforms.value],
      selectedTypes: [...selTypes.value],
      selectedTiers: [...selTiers.value],
    }
    showBulkEdit.value = true
  }

  const openBulkEditFiltered = async () => {
    const filters = buildBulkEditFilterSnapshot()
    const preview = await adminAPI.accounts.list(1, 100, filters)
    const upstreamAccount = preview.items[0]
    const { selectedPlatforms, selectedTypes, selectedTiers } = collectSelectionMetadata(preview.items)
    bulkEditTarget.value = {
      mode: 'filtered',
      filters,
      previewCount: preview.total,
      upstreamAccountId: upstreamAccount?.id,
      upstreamAccountType: upstreamAccount?.type,
      upstreamAccountPlatform: upstreamAccount?.platform,
      selectedPlatforms,
      selectedTypes,
      selectedTiers,
    }
    showBulkEdit.value = true
  }

  const handleBulkUpdated = () => {
    showBulkEdit.value = false
    bulkEditTarget.value = null
    clearSelection()
    reload()
  }
  const handleDataImported = () => {
    showImportData.value = false
    reload()
  }
  const ACCOUNT_UNGROUPED_GROUP_QUERY_VALUE = 'ungrouped'
  const ACCOUNT_PRIVACY_MODE_UNSET_QUERY_VALUE = '__unset__'
  const ACCOUNT_SUBSCRIPTION_TIER_UNRECOGNIZED_QUERY_VALUE = '__unrecognized__'
  const buildAccountQueryFilters = () => ({
    platform: params.platform || '',
    type: params.type || '',
    status: params.status || '',
    group: params.group || '',
    privacy_mode: params.privacy_mode || '',
    expiry_status: params.expiry_status || '',
    subscription_tier: params.subscription_tier || '',
    search: params.search || '',
    sort_by: sortState.sort_by,
    sort_order: sortState.sort_order,
  })
  const accountMatchesCurrentFilters = (account: Account) => {
    const filters = buildAccountQueryFilters()
    if (filters.platform && account.platform !== filters.platform) return false
    if (filters.type && account.type !== filters.type) return false
    if (filters.status) {
      const now = Date.now()
      const rateLimitResetAt = account.rate_limit_reset_at
        ? new Date(account.rate_limit_reset_at).getTime()
        : Number.NaN
      const isRateLimited = Number.isFinite(rateLimitResetAt) && rateLimitResetAt > now
      const tempUnschedUntil = account.temp_unschedulable_until
        ? new Date(account.temp_unschedulable_until).getTime()
        : Number.NaN
      const isTempUnschedulable = Number.isFinite(tempUnschedUntil) && tempUnschedUntil > now

      if (filters.status === 'active') {
        if (account.status !== 'active' || isRateLimited || isTempUnschedulable || !account.schedulable)
          return false
      } else if (filters.status === 'rate_limited') {
        if (account.status !== 'active' || !isRateLimited || isTempUnschedulable) return false
      } else if (filters.status === 'temp_unschedulable') {
        if (account.status !== 'active' || !isTempUnschedulable) return false
      } else if (filters.status === 'unschedulable') {
        if (account.status !== 'active' || account.schedulable || isRateLimited || isTempUnschedulable)
          return false
      } else if (account.status !== filters.status) {
        return false
      }
    }
    if (filters.group) {
      const groupIds = account.group_ids ?? account.groups?.map((group) => group.id) ?? []
      if (filters.group === ACCOUNT_UNGROUPED_GROUP_QUERY_VALUE) {
        if (groupIds.length > 0) return false
      } else if (!groupIds.includes(filters.group)) {
        return false
      }
    }
    const privacyMode = typeof account.extra?.privacy_mode === 'string' ? account.extra.privacy_mode : ''
    if (filters.privacy_mode) {
      if (filters.privacy_mode === ACCOUNT_PRIVACY_MODE_UNSET_QUERY_VALUE) {
        if (privacyMode.trim() !== '') return false
      } else if (privacyMode !== filters.privacy_mode) {
        return false
      }
    }
    if (filters.expiry_status && getAccountExpiryState(account.expires_at) !== filters.expiry_status) {
      return false
    }
    if (filters.subscription_tier) {
      const tier = account.subscription_tier || ''
      if (filters.subscription_tier === ACCOUNT_SUBSCRIPTION_TIER_UNRECOGNIZED_QUERY_VALUE) {
        if (tier) return false
      } else if (tier !== filters.subscription_tier) {
        return false
      }
    }
    const search = String(filters.search || '')
      .trim()
      .toLowerCase()
    if (search && !account.name.toLowerCase().includes(search)) return false
    return true
  }
  const mergeRuntimeFields = (oldAccount: Account, updatedAccount: Account): Account => ({
    ...updatedAccount,
    current_concurrency: updatedAccount.current_concurrency ?? oldAccount.current_concurrency,
    current_window_cost: updatedAccount.current_window_cost ?? oldAccount.current_window_cost,
    active_sessions: updatedAccount.active_sessions ?? oldAccount.active_sessions,
  })

  const syncPaginationAfterLocalRemoval = () => {
    const nextTotal = Math.max(0, pagination.total - 1)
    pagination.total = nextTotal
    pagination.pages = nextTotal > 0 ? Math.ceil(nextTotal / pagination.page_size) : 0

    const maxPage = Math.max(1, pagination.pages || 1)

    if (pagination.page > maxPage) {
      pagination.page = maxPage
    }
    // 行被本地移除后不立刻全量补页，改为提示用户手动同步。
    hasPendingListSync.value = nextTotal > 0
  }

  const patchAccountInList = (updatedAccount: Account) => {
    const index = accounts.value.findIndex((account) => account.id === updatedAccount.id)
    if (index === -1) return
    const mergedAccount = mergeRuntimeFields(accounts.value[index], updatedAccount)
    if (!accountMatchesCurrentFilters(mergedAccount)) {
      accounts.value = accounts.value.filter((account) => account.id !== mergedAccount.id)
      syncPaginationAfterLocalRemoval()
      removeSelectedAccounts([mergedAccount.id])
      if (menu.acc?.id === mergedAccount.id) {
        menu.show = false
        menu.acc = null
      }
      return
    }
    const nextAccounts = [...accounts.value]
    nextAccounts[index] = mergedAccount
    accounts.value = nextAccounts
    syncAccountRefs(mergedAccount)
  }
  const patchUpstreamBillingSnapshot = (accountID: string, snapshot: UpstreamBillingProbeSnapshot) => {
    const account = accounts.value.find((item) => item.id === accountID)
    if (!account) return
    markUpstreamBillingSortRefresh()
    upstreamBillingNow.value = Date.now()
    patchAccountInList({
      ...account,
      extra: { ...account.extra, upstream_billing_probe: snapshot },
    })
  }
  const refreshAccountsAfterUpstreamBillingProbe = async () => {
    try {
      await load()
    } catch (error) {
      console.error('Failed to refresh accounts after upstream billing probe:', error)
    }
  }
  const handleProbeUpstreamBilling = async (account: Account) => {
    if (probingUpstreamBilling.has(account.id)) return
    probingUpstreamBilling.add(account.id)
    try {
      const result = await adminAPI.accounts.probeUpstreamBilling(account.id)
      if (result.snapshot) {
        patchUpstreamBillingSnapshot(account.id, result.snapshot)
        await refreshAccountsAfterUpstreamBillingProbe()
      }
    } catch (error) {
      console.error('Failed to probe upstream billing:', error)
      appStore.showError(extractApiErrorMessage(error, t('admin.accounts.upstreamBilling.probeFailed')))
    } finally {
      probingUpstreamBilling.delete(account.id)
    }
  }
  const handleAccountUpdated = (updatedAccount: Account) => {
    patchAccountInList(updatedAccount)
    enterAutoRefreshSilentWindow()
  }
  const formatExportTimestamp = () => {
    return formatDateValue(new Date(), 'YYYYMMDDHHmmss')
  }
  const openExportDataDialog = () => {
    includeProxyOnExport.value = true
    showExportDataDialog.value = true
  }
  const handleExportData = async () => {
    if (exportingData.value) return
    exportingData.value = true
    // Keep the confirmed scope on retry and release the confirmation dialog before step-up.
    const options =
      selIds.value.length > 0
        ? { ids: [...selIds.value], includeProxies: includeProxyOnExport.value }
        : { filters: buildAccountQueryFilters(), includeProxies: includeProxyOnExport.value }
    showExportDataDialog.value = false
    try {
      const dataPayload = await accountExportStepUp.run(() => adminAPI.accounts.exportData(options))
      const timestamp = formatExportTimestamp()
      const filename = `easysub2api-account-${timestamp}.json`
      const blob = new Blob([JSON.stringify(dataPayload, null, 2)], { type: 'application/json' })
      const url = URL.createObjectURL(blob)
      const link = document.createElement('a')
      link.href = url
      link.download = filename
      link.click()
      URL.revokeObjectURL(url)
      // spark 影子账号被后端排除出备份(其凭据透传母账号、调度配置不可经凭据型导入重建);
      // 跳过非零时明确提示用户,避免「下载成功但少了账号」的静默丢失。
      if (dataPayload.skipped_shadows && dataPayload.skipped_shadows > 0) {
        appStore.showWarning(
          t('admin.accounts.dataExportedSkippedShadows', { count: dataPayload.skipped_shadows }),
        )
      } else {
        appStore.showSuccess(t('admin.accounts.dataExported'))
      }
    } catch (error: any) {
      if (isStepUpCancelled(error)) {
        // 用户主动取消 step-up 验证，静默返回，不弹错误提示。
      } else if (isStepUpBlocked(error)) {
        appStore.showError(
          stepUpBlockReason(error) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
            ? t('stepUp.adminApiKeyForbidden')
            : t('stepUp.notEnabled'),
        )
      } else {
        appStore.showError(error?.message || t('admin.accounts.dataExportFailed'))
      }
    } finally {
      exportingData.value = false
    }
  }
  const accountExportStepUp = useStepUp()
  const closeTestModal = () => {
    showTest.value = false
    testingAcc.value = null
  }
  const closeStatsModal = () => {
    showStats.value = false
    statsAcc.value = null
  }
  const closeReAuthModal = () => {
    showReAuth.value = false
    reAuthAcc.value = null
  }
  const handleTest = (a: Account) => {
    testingAcc.value = a
    showTest.value = true
  }
  const handleViewStats = (a: Account) => {
    statsAcc.value = a
    showStats.value = true
  }
  const handleSchedule = async (a: Account) => {
    scheduleAcc.value = a
    scheduleModelOptions.value = []
    showSchedulePanel.value = true
    try {
      const models = await adminAPI.accounts.getAvailableModels(a.id)
      scheduleModelOptions.value = models.map((m: ClaudeModel) => ({
        value: m.id,
        label: m.display_name || m.id,
      }))
    } catch {
      scheduleModelOptions.value = []
    }
  }
  const closeSchedulePanel = () => {
    showSchedulePanel.value = false
    scheduleAcc.value = null
    scheduleModelOptions.value = []
  }
  const handleReAuth = (a: Account) => {
    reAuthAcc.value = a
    showReAuth.value = true
  }
  const duplicatingAccountIDs = new Set<string>()
  const handleDuplicateAccount = async (a: Account) => {
    if (duplicatingAccountIDs.has(a.id)) return
    duplicatingAccountIDs.add(a.id)
    try {
      const duplicate = await adminAPI.accounts.duplicate(a.id)
      appStore.showSuccess(t('admin.accounts.duplicateSuccess', { name: duplicate.name }))
      reload()
    } catch (error: any) {
      console.error('Failed to duplicate account:', error)
      appStore.showError(error?.message || t('admin.accounts.duplicateFailed'))
    } finally {
      duplicatingAccountIDs.delete(a.id)
    }
  }
  const handleRefresh = async (a: Account) => {
    try {
      const updated = await adminAPI.accounts.refreshCredentials(a.id)
      patchAccountInList(updated)
      enterAutoRefreshSilentWindow()
    } catch (error) {
      console.error('Failed to refresh credentials:', error)
    }
  }
  const handleRecoverState = async (a: Account) => {
    try {
      const updated = await adminAPI.accounts.recoverState(a.id)
      patchAccountInList(updated)
      enterAutoRefreshSilentWindow()
      appStore.showSuccess(t('admin.accounts.recoverStateSuccess'))
    } catch (error: any) {
      console.error('Failed to recover account state:', error)
      appStore.showError(error?.message || t('admin.accounts.recoverStateFailed'))
    }
  }
  const handleResetQuota = async (a: Account) => {
    try {
      const updated = await adminAPI.accounts.resetAccountQuota(a.id)
      patchAccountInList(updated)
      enterAutoRefreshSilentWindow()
      appStore.showSuccess(t('common.success'))
    } catch (error) {
      console.error('Failed to reset quota:', error)
    }
  }

  const privacyResultMessageKey = (account: Account): { type: 'success' | 'error'; key: string } => {
    const mode = typeof account.extra?.privacy_mode === 'string' ? account.extra.privacy_mode : ''
    if (account.platform === 'openai') {
      switch (mode) {
        case 'training_off':
          return { type: 'success', key: 'admin.accounts.privacyTrainingOff' }
        case 'training_set_cf_blocked':
          return { type: 'error', key: 'admin.accounts.privacyCfBlocked' }
        default:
          return { type: 'error', key: 'admin.accounts.privacyFailed' }
      }
    }
    return { type: 'error', key: 'admin.accounts.privacyFailed' }
  }

  const handleSetPrivacy = async (a: Account) => {
    try {
      const updated = await adminAPI.accounts.setPrivacy(a.id)
      patchAccountInList(updated)
      enterAutoRefreshSilentWindow()
      const result = privacyResultMessageKey(updated)
      if (result.type === 'success') {
        appStore.showSuccess(t(result.key))
      } else {
        appStore.showError(t(result.key))
      }
    } catch (error: any) {
      console.error('Failed to set privacy:', error)
      appStore.showError(error?.response?.data?.message || t('admin.accounts.privacyFailed'))
    }
  }
  const onRevertFallback = async (a: Account) => {
    try {
      await adminAPI.accounts.revertProxyFallback(a.id)
      appStore.showSuccess(t('admin.accounts.revertProxySuccess'))
      reload()
    } catch (error: any) {
      console.error('Failed to revert proxy fallback:', error)
      appStore.showError(error?.response?.data?.message || t('admin.accounts.revertProxyFailed'))
    }
  }
  const handleCreateSparkShadow = (a: Account) => {
    creatingShadowAcc.value = a
    showCreateShadowDialog.value = true
  }
  const confirmCreateSparkShadow = async () => {
    const a = creatingShadowAcc.value
    if (!a) return
    try {
      await adminAPI.accounts.createSparkShadow(a.id, { name: `${a.name} (Spark)` })
      showCreateShadowDialog.value = false
      creatingShadowAcc.value = null
      appStore.showSuccess(t('admin.accounts.createSparkShadowSuccess'))
      reload()
    } catch (error: any) {
      console.error('Failed to create spark shadow:', error)
      appStore.showError(error?.response?.data?.message || t('admin.accounts.createSparkShadowFailed'))
    }
  }
  const handleDelete = (a: Account) => {
    deletingAcc.value = a
    showDeleteDialog.value = true
  }
  const confirmDelete = async () => {
    if (!deletingAcc.value) return
    try {
      await adminAPI.accounts.delete(deletingAcc.value.id)
      showDeleteDialog.value = false
      deletingAcc.value = null
      reload()
    } catch (error) {
      console.error('Failed to delete account:', error)
    }
  }
  const handleToggleSchedulable = async (a: Account) => {
    const nextSchedulable = !a.schedulable
    togglingSchedulable.value = a.id
    try {
      const updated = await adminAPI.accounts.setSchedulable(a.id, nextSchedulable)
      updateSchedulableInList([a.id], updated?.schedulable ?? nextSchedulable)
      enterAutoRefreshSilentWindow()
    } catch (error) {
      console.error('Failed to toggle schedulable:', error)
      appStore.showError(t('admin.accounts.failedToToggleSchedulable'))
    } finally {
      togglingSchedulable.value = null
    }
  }
  const handleShowTempUnsched = (a: Account) => {
    tempUnschedAcc.value = a
    showTempUnsched.value = true
  }
  const handleTempUnschedReset = async (updated: Account) => {
    showTempUnsched.value = false
    tempUnschedAcc.value = null
    patchAccountInList(updated)
    enterAutoRefreshSilentWindow()
  }
  type AccountDisplayExpiry = number | string | null | undefined
  const getAccountDisplayExpiry = (account: Account): AccountDisplayExpiry => {
    const subscriptionExpiresAt =
      account.credentials?.subscription_expires_at || account.parent_subscription_expires_at
    return typeof subscriptionExpiresAt === 'string' && subscriptionExpiresAt.trim()
      ? subscriptionExpiresAt
      : account.expires_at
  }
  const parseAccountExpiry = (value: AccountDisplayExpiry) => {
    if (!value) return null
    const parsed = typeof value === 'number' ? dayjs.unix(value) : dayjs(value)
    return parsed.isValid() ? parsed : null
  }
  const formatExpiresAt = (value: AccountDisplayExpiry) => {
    const parsed = parseAccountExpiry(value)
    if (!parsed) return '-'
    return parsed.format(typeof value === 'string' ? 'YYYY-MM-DD' : 'YYYY-MM-DD HH:mm')
  }
  type AccountExpiryState = 'none' | 'valid' | 'expiring' | 'expired'
  const getAccountExpiryState = (value: AccountDisplayExpiry): AccountExpiryState => {
    if (!value) return 'none'
    const expiresAt = parseAccountExpiry(value)
    if (!expiresAt) return 'none'
    const now = dayjs()
    if (!expiresAt.isAfter(now)) return 'expired'
    if (expiresAt.diff(now, 'day', true) <= 7) return 'expiring'
    return 'valid'
  }
  const formatAccountExpiry = (value: AccountDisplayExpiry) => {
    return t('admin.accounts.accountExpiresAt', { time: formatExpiresAt(value) })
  }
  // 所绑定代理的有效期(逻辑同 /admin/proxies,见 utils/proxyExpiry)
  const proxyExpiryBadge = (p: AccountProxy): string => proxyExpiryBadgeClass(p.expires_at, p.status)
  const proxyExpiryText = (p: AccountProxy): string => {
    const { key, params } = proxyExpiryLabelKey(p.expires_at, p.status)
    return params ? t(key, params) : t(key)
  }

  // 表格滚动时关闭行操作菜单，并让顶部工具菜单继续贴紧触发按钮。
  const handleScroll = (event: Event) => {
    if (event.target instanceof Element && event.target.closest('.action-menu-content')) return
    menu.show = false
    if (showAccountToolsDropdown.value) updateAccountToolsDropdownPosition()
  }

  const handleViewportResize = () => {
    if (showAccountToolsDropdown.value) updateAccountToolsDropdownPosition()
  }

  // 点击外部关闭顶部下拉菜单
  const handleClickOutside = (event: MouseEvent) => {
    const target = event.target as HTMLElement
    if (accountToolsDropdownRef.value && !accountToolsDropdownRef.value.contains(target)) {
      showAccountToolsDropdown.value = false
    }
    if (autoRefreshDropdownRef.value && !autoRefreshDropdownRef.value.contains(target)) {
      showAutoRefreshDropdown.value = false
    }
  }

  onMounted(async () => {
    if (typeof window !== 'undefined') {
      desktopViewportMediaQuery = window.matchMedia(desktopViewportQuery)
      isDesktopViewport.value = desktopViewportMediaQuery.matches
      desktopViewportListener = (event: MediaQueryListEvent) => {
        isDesktopViewport.value = event.matches
      }
      if (typeof desktopViewportMediaQuery.addEventListener === 'function') {
        desktopViewportMediaQuery.addEventListener('change', desktopViewportListener)
      } else {
        desktopViewportMediaQuery.addListener(desktopViewportListener)
      }
    }

    load()
    loadUpstreamBillingProbeGlobalState()
    const [proxiesResult, groupsResult] = await Promise.allSettled([
      adminAPI.proxies.getAll(),
      adminAPI.groups.getAll(),
    ])
    if (proxiesResult.status === 'fulfilled') {
      proxies.value = proxiesResult.value
    } else {
      console.error('Failed to load proxies:', proxiesResult.reason)
    }
    if (groupsResult.status === 'fulfilled') {
      groups.value = groupsResult.value
    } else {
      console.error('Failed to load groups:', groupsResult.reason)
    }
    window.addEventListener('scroll', handleScroll, true)
    window.addEventListener('resize', handleViewportResize)
    document.addEventListener('click', handleClickOutside)

    if (autoRefreshEnabled.value) {
      autoRefreshCountdown.value = autoRefreshIntervalSeconds.value
      resumeAutoRefresh()
    } else {
      pauseAutoRefresh()
    }
  })

  onUnmounted(() => {
    if (usageBatchFlushTimer !== null) {
      clearTimeout(usageBatchFlushTimer)
      usageBatchFlushTimer = null
    }
    pendingUsageBatchIds.clear()
    window.removeEventListener('scroll', handleScroll, true)
    window.removeEventListener('resize', handleViewportResize)
    document.removeEventListener('click', handleClickOutside)
    if (desktopViewportMediaQuery && desktopViewportListener) {
      if (typeof desktopViewportMediaQuery.removeEventListener === 'function') {
        desktopViewportMediaQuery.removeEventListener('change', desktopViewportListener)
      } else {
        desktopViewportMediaQuery.removeListener(desktopViewportListener)
      }
    }
    desktopViewportListener = null
    desktopViewportMediaQuery = null
  })

  const $ = ui.bindings({
    loading,
    handleManualRefresh,
    showCreate,
    showAutoRefreshDropdown,
    showAccountToolsDropdown,
    t,
    autoRefreshEnabled,
    autoRefreshCountdown,
    setAutoRefreshEnabled,
    autoRefreshIntervals,
    setAutoRefreshInterval,
    autoRefreshIntervalLabel,
    autoRefreshIntervalSeconds,
    toggleAccountToolsDropdown,
    accountToolsDropdownStyle,
    accountToolsDropdownPosition,
    openSyncFromCrs,
    openImportData,
    openExportDataDialogFromMenu,
    selIds,
    openErrorPassthrough,
    openTLSFingerprintProfiles,
    toggleableColumns,
    toggleColumn,
    isColumnVisible,
    params,
    groups,
    debouncedReload,
    syncPendingListChanges,
    hasPendingListSync,
    pagination,
    selectingAllResults,
    allResultsSelected,
    handleBulkDelete,
    handleBulkResetStatus,
    handleBulkRefreshToken,
    handleBulkProbeUpstreamBilling,
    openBulkFingerprint,
    openBulkEditSelected,
    openBulkEditFiltered,
    clearSelection,
    selectPage,
    handleSelectAllResults,
    handleBulkToggleSchedulable,
    cols,
    accounts,
    handleSort,
    ACCOUNT_SORT_STORAGE_KEY,
    allVisibleSelected,
    toggleSelectAllVisible,
    isSelected,
    toggleSel,
    accountHomepageUrl,
    loginInfoAccount,
    accountDisplayEmail,
    getAccountExpiryState,
    getAccountDisplayExpiry,
    formatAccountExpiry,
    getOpenAIAuthMode,
    getAccountPlanType,
    getOpenAICompactMeta,
    getOpenAICompactTitle,
    handleFingerprint,
    updateFingerprint,
    handleShowTempUnsched,
    togglingSchedulable,
    handleToggleSchedulable,
    todayStatsByAccountId,
    todayStatsLoading,
    todayStatsError,
    usageManualRefreshToken,
    usageBatchByAccountId,
    usageBatchErrorByAccountId,
    usageBatchLoadingByAccountId,
    isDesktopViewport,
    queueBatchedUsage,
    handleAccountUpdated,
    handleAccountUsageLoaded,
    formatDateTime,
    proxyExpiryBadge,
    proxyExpiryText,
    onRevertFallback,
    formatMultiplier,
    upstreamBillingProbeGloballyEnabled,
    upstreamBillingNow,
    probingUpstreamBilling,
    handleProbeUpstreamBilling,
    appStore,
    getSchedulerScoreRows,
    formatSchedulerScoreGroup,
    formatSchedulerScore,
    formatStickySchedulerScore,
    formatRelativeTime,
    handleEdit,
    handleDelete,
    openMenu,
    handlePageChange,
    handlePageSizeChange,
    proxies,
    reload,
    showEdit,
    edAcc,
    showReAuth,
    reAuthAcc,
    closeReAuthModal,
    showTest,
    testingAcc,
    closeTestModal,
    bulkFingerprintTargets,
    removeSelectedAccounts,
    fingerprintAcc,
    showStats,
    statsAcc,
    closeStatsModal,
    showSchedulePanel,
    scheduleAcc,
    scheduleModelOptions,
    closeSchedulePanel,
    menu,
    handleTest,
    handleViewStats,
    handleSchedule,
    handleDuplicateAccount,
    handleReAuth,
    handleRefresh,
    handleRecoverState,
    handleResetQuota,
    handleSetPrivacy,
    handleCreateSparkShadow,
    showSync,
    showImportData,
    handleDataImported,
    showBulkEdit,
    bulkEditTarget,
    selPlatforms,
    selTypes,
    selTiers,
    handleBulkUpdated,
    showTempUnsched,
    tempUnschedAcc,
    handleTempUnschedReset,
    showDeleteDialog,
    deletingAcc,
    confirmDelete,
    showCreateShadowDialog,
    creatingShadowAcc,
    confirmCreateSparkShadow,
    showExportDataDialog,
    handleExportData,
    includeProxyOnExport,
    showErrorPassthrough,
    showTLSFingerprintProfiles,
    accountExportStepUp,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-ad6b8b950': '',
        slots: {
          'header-actions': () => (
            <AccountTableActions
              {...ui.props({
                'data-s-ad6b8b950': '',
                loading: $.loading,
                onRefresh: $.handleManualRefresh,
                onCreate: () => {
                  $.showCreate = true
                },
                slots: {
                  after: () => (
                    <>
                      {
                        <div
                          {...ui.dom({
                            'data-s-ad6b8b950': '',
                            className: 'views-admin-accounts-view__panel-2',
                            ref: ctx.attach('autoRefreshDropdownRef', autoRefreshDropdownRef),
                          })}
                        >
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-ad6b8b950': '',
                                variant: 'outline',
                                onClick: () => {
                                  $.showAutoRefreshDropdown = !$.showAutoRefreshDropdown
                                  $.showAccountToolsDropdown = false
                                },
                                className: 'views-admin-accounts-view__action btn btn-secondary',
                                title: $.t('admin.accounts.autoRefresh'),
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    name: 'refresh',
                                    size: 'sm',
                                    className: [
                                      $.autoRefreshEnabled ? 'views-admin-accounts-view__icon-6' : '',
                                    ],
                                  })}
                                />
                              }
                              {
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text">
                                  {ui.text(
                                    $.autoRefreshEnabled
                                      ? $.t('admin.accounts.autoRefreshCountdown', {
                                          seconds: $.autoRefreshCountdown,
                                        })
                                      : $.t('admin.accounts.autoRefresh'),
                                  )}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {$.showAutoRefreshDropdown ? (
                            <div
                              data-s-ad6b8b950=""
                              className="views-admin-accounts-view__panel-3 dropdown dropdown--menu"
                            >
                              {
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-4">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.setAutoRefreshEnabled(!$.autoRefreshEnabled)
                                        },
                                        className: 'views-admin-accounts-view__action-2 dropdown-item',
                                      })}
                                    >
                                      {
                                        <span data-s-ad6b8b950="">
                                          {ui.text($.t('admin.accounts.enableAutoRefresh'))}
                                        </span>
                                      }
                                      {$.autoRefreshEnabled ? (
                                        <Icon
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            name: 'check',
                                            size: 'sm',
                                            className: 'views-admin-accounts-view__icon',
                                          })}
                                        />
                                      ) : null}
                                    </LiquidButton>
                                  }
                                  {<div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-5" />}
                                  {ui.list($.autoRefreshIntervals, (sec) => (
                                    <LiquidButton
                                      key={sec}
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.setAutoRefreshInterval(sec)
                                        },
                                        className: 'views-admin-accounts-view__action-2 dropdown-item',
                                      })}
                                    >
                                      {
                                        <span data-s-ad6b8b950="">
                                          {ui.text($.autoRefreshIntervalLabel(sec))}
                                        </span>
                                      }
                                      {$.autoRefreshIntervalSeconds === sec ? (
                                        <Icon
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            name: 'check',
                                            size: 'sm',
                                            className: 'views-admin-accounts-view__icon',
                                          })}
                                        />
                                      ) : null}
                                    </LiquidButton>
                                  ))}
                                </div>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <div
                          {...ui.dom({
                            'data-s-ad6b8b950': '',
                            className: 'views-admin-accounts-view__panel-2',
                            ref: ctx.attach('accountToolsDropdownRef', accountToolsDropdownRef),
                          })}
                        >
                          {
                            <button
                              {...ui.dom({
                                'data-s-ad6b8b950': '',
                                ref: ctx.attach('accountToolsTriggerRef', accountToolsTriggerRef),
                                onClick: $.toggleAccountToolsDropdown,
                                className: 'views-admin-accounts-view__action btn btn-secondary',
                                title: $.t('admin.accounts.moreActions'),
                                'aria-expanded': $.showAccountToolsDropdown,
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    name: 'more',
                                    size: 'sm',
                                    className: 'views-admin-accounts-view__icon-2',
                                  })}
                                />
                              }
                              {
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text">
                                  {ui.text($.t('admin.accounts.moreActions'))}
                                </span>
                              }
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    name: 'chevronDown',
                                    size: 'xs',
                                    className: 'views-admin-accounts-view__icon-3',
                                  })}
                                />
                              }
                            </button>
                          }
                          {
                            <ui.Portal {...ui.props({ 'data-s-ad6b8b950': '', to: 'body' })}>
                              {$.showAccountToolsDropdown ? (
                                <div
                                  {...ui.dom({
                                    'data-s-ad6b8b950': '',
                                    className: 'views-admin-accounts-view__panel-6 dropdown dropdown--portal',
                                    style: $.accountToolsDropdownStyle,
                                    onClick: ui.event(['stop'], () => {}),
                                  })}
                                >
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-ad6b8b950': '',
                                        className: 'views-admin-accounts-view__panel-7',
                                        style: {
                                          maxHeight: `${$.accountToolsDropdownPosition.maxHeight}px`,
                                        },
                                      })}
                                    >
                                      {
                                        <div
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__panel-8"
                                        >
                                          {
                                            <div
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__panel-9"
                                            >
                                              {ui.text($.t('admin.accounts.dataActions'))}
                                            </div>
                                          }
                                        </div>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            variant: 'ghost',
                                            className: 'dropdown-item',
                                            onClick: $.openSyncFromCrs,
                                          })}
                                        >
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-2 account-tools-menu-icon"
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-ad6b8b950': '',
                                                    name: 'sync',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </span>
                                          }
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-3"
                                            >
                                              {ui.text($.t('admin.accounts.syncFromCrs'))}
                                            </span>
                                          }
                                        </LiquidButton>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            variant: 'ghost',
                                            className: 'dropdown-item',
                                            onClick: $.openImportData,
                                          })}
                                        >
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-4 account-tools-menu-icon"
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-ad6b8b950': '',
                                                    name: 'upload',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </span>
                                          }
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-3"
                                            >
                                              {ui.text($.t('admin.accounts.dataImport'))}
                                            </span>
                                          }
                                        </LiquidButton>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            variant: 'ghost',
                                            className: 'dropdown-item',
                                            onClick: $.openExportDataDialogFromMenu,
                                          })}
                                        >
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-5 account-tools-menu-icon"
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-ad6b8b950': '',
                                                    name: 'download',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </span>
                                          }
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-3"
                                            >
                                              {ui.text(
                                                $.selIds.length
                                                  ? $.t('admin.accounts.dataExportSelected')
                                                  : $.t('admin.accounts.dataExport'),
                                              )}
                                            </span>
                                          }
                                          {$.selIds.length ? (
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-6"
                                            >
                                              {ui.text(
                                                $.t('admin.accounts.selectedCount', {
                                                  count: $.selIds.length,
                                                }),
                                              )}
                                            </span>
                                          ) : null}
                                        </LiquidButton>
                                      }
                                      {
                                        <div
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__panel-10"
                                        />
                                      }
                                      {
                                        <div
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__panel-8"
                                        >
                                          {
                                            <div
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__panel-9"
                                            >
                                              {ui.text($.t('admin.accounts.toolActions'))}
                                            </div>
                                          }
                                        </div>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            variant: 'ghost',
                                            className: 'dropdown-item',
                                            onClick: $.openErrorPassthrough,
                                          })}
                                        >
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-7 account-tools-menu-icon"
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-ad6b8b950': '',
                                                    name: 'shield',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </span>
                                          }
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-3"
                                            >
                                              {ui.text($.t('admin.errorPassthrough.title'))}
                                            </span>
                                          }
                                        </LiquidButton>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            variant: 'ghost',
                                            className: 'dropdown-item',
                                            onClick: $.openTLSFingerprintProfiles,
                                          })}
                                        >
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-8 account-tools-menu-icon"
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-ad6b8b950': '',
                                                    name: 'lock',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </span>
                                          }
                                          {
                                            <span
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__text-3"
                                            >
                                              {ui.text($.t('admin.tlsFingerprintProfiles.title'))}
                                            </span>
                                          }
                                        </LiquidButton>
                                      }
                                      {
                                        <div
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__panel-10"
                                        />
                                      }
                                      {
                                        <div
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__panel-8"
                                        >
                                          {
                                            <div
                                              data-s-ad6b8b950=""
                                              className="views-admin-accounts-view__panel-11"
                                            >
                                              {
                                                <span
                                                  data-s-ad6b8b950=""
                                                  className="views-admin-accounts-view__panel-9"
                                                >
                                                  {ui.text($.t('admin.accounts.viewColumns'))}
                                                </span>
                                              }
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-ad6b8b950': '',
                                                    name: 'grid',
                                                    size: 'sm',
                                                    className: 'views-admin-accounts-view__icon-4',
                                                  })}
                                                />
                                              }
                                            </div>
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__panel-12"
                                        >
                                          {ui.list($.toggleableColumns, (col) => (
                                            <LiquidButton
                                              key={col.key}
                                              {...ui.props({
                                                'data-s-ad6b8b950': '',
                                                variant: 'ghost',
                                                onClick: () => {
                                                  $.toggleColumn(col.key)
                                                },
                                                className:
                                                  'views-admin-accounts-view__action-3 dropdown-item',
                                              })}
                                            >
                                              {
                                                <span
                                                  data-s-ad6b8b950=""
                                                  className="views-admin-accounts-view__text-9"
                                                >
                                                  {ui.text(col.label)}
                                                </span>
                                              }
                                              {$.isColumnVisible(col.key) ? (
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-ad6b8b950': '',
                                                    name: 'check',
                                                    size: 'sm',
                                                    className: 'views-admin-accounts-view__icon',
                                                  })}
                                                />
                                              ) : null}
                                            </LiquidButton>
                                          ))}
                                        </div>
                                      }
                                    </div>
                                  }
                                </div>
                              ) : null}
                            </ui.Portal>
                          }
                        </div>
                      }
                    </>
                  ),
                },
              })}
            />
          ),
        },
      })}
    >
      {
        <TablePageLayout
          {...ui.props({
            'data-s-ad6b8b950': '',
            slots: {
              filters: () => (
                <>
                  {
                    <AccountTableFilters
                      {...ui.props({
                        'data-s-ad6b8b950': '',
                        filters: $.params,
                        groups: $.groups,
                        onUpdateFilters: (newFilters: any) => Object.assign($.params, newFilters),
                        onChange: $.debouncedReload,
                        onUpdateSearchQuery: ui.chain(($next: any) => {
                          $.params.search = $next
                        }, $.debouncedReload),
                        searchQuery: $.params.search,
                      })}
                    />
                  }
                  {$.hasPendingListSync ? (
                    <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-13">
                      {<span data-s-ad6b8b950="">{ui.text($.t('admin.accounts.listPendingSyncHint'))}</span>}
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-ad6b8b950': '',
                            variant: 'outline',
                            className: 'views-admin-accounts-view__action-4 btn btn-secondary',
                            onClick: $.syncPendingListChanges,
                          })}
                        >
                          {ui.text($.t('admin.accounts.listPendingSyncAction'))}
                        </LiquidButton>
                      }
                    </div>
                  ) : null}
                </>
              ),
              table: () => (
                <>
                  {
                    <AccountBulkActionsBar
                      {...ui.props({
                        'data-s-ad6b8b950': '',
                        selectedIds: $.selIds,
                        totalResults: $.pagination.total,
                        selectingAll: $.selectingAllResults,
                        allResultsSelected: $.allResultsSelected,
                        onDelete: $.handleBulkDelete,
                        onResetStatus: $.handleBulkResetStatus,
                        onRefreshToken: $.handleBulkRefreshToken,
                        onProbeUpstreamBilling: $.handleBulkProbeUpstreamBilling,
                        onFingerprint: $.openBulkFingerprint,
                        onEditSelected: $.openBulkEditSelected,
                        onEditFiltered: $.openBulkEditFiltered,
                        onClear: $.clearSelection,
                        onSelectPage: $.selectPage,
                        onSelectAllResults: $.handleSelectAllResults,
                        onToggleSchedulable: $.handleBulkToggleSchedulable,
                      })}
                    />
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-ad6b8b950': '',
                        ref: ctx.attach('accountTableRef', accountTableRef),
                        className: 'views-admin-accounts-view__panel-14',
                      })}
                    >
                      {
                        <DataTable
                          {...ui.props({
                            'data-s-ad6b8b950': '',
                            ref: ctx.attach('dataTableRef', dataTableRef),
                            columns: $.cols,
                            data: $.accounts,
                            loading: $.loading && $.accounts.length === 0,
                            rowKey: 'id',
                            serverSideSort: true,
                            onSort: $.handleSort,
                            defaultSortKey: 'name',
                            defaultSortOrder: 'asc',
                            sortStorageKey: $.ACCOUNT_SORT_STORAGE_KEY,
                            estimateRowHeight: 156,
                            overscan: 5,
                            virtualizeThreshold: 50,
                            slots: {
                              'header-select': () => (
                                <input
                                  {...ui.dom({
                                    'data-s-ad6b8b950': '',
                                    type: 'checkbox',
                                    className: 'views-admin-accounts-view__field',
                                    checked: $.allVisibleSelected,
                                    onClick: ui.event(['stop'], () => {}),
                                    onNativeChange: ($event: any) => {
                                      $.toggleSelectAllVisible($event)
                                    },
                                  })}
                                />
                              ),
                              'cell-select': ({ row }: any) => (
                                <input
                                  {...ui.dom({
                                    'data-s-ad6b8b950': '',
                                    type: 'checkbox',
                                    checked: $.isSelected(row.id),
                                    onNativeChange: () => {
                                      $.toggleSel(row.id)
                                    },
                                    className: 'views-admin-accounts-view__field-2',
                                  })}
                                />
                              ),
                              'cell-id': ({ value }: any) => (
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-10">
                                  {'#'}
                                  {ui.text(value)}
                                </span>
                              ),
                              'cell-name': ({ row, value }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-15">
                                  {$.accountHomepageUrl(row) ? (
                                    <HelpTooltip
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        content: $.accountHomepageUrl(row),
                                        widthClass: 'views-admin-accounts-view__state',
                                        className: 'views-admin-accounts-view__help-tooltip',
                                        slots: {
                                          trigger: () => (
                                            <a
                                              {...ui.dom({
                                                'data-s-ad6b8b950': '',
                                                href: $.accountHomepageUrl(row),
                                                target: '_blank',
                                                rel: 'noopener noreferrer',
                                                className: 'views-admin-accounts-view__link',
                                              })}
                                            >
                                              {ui.text(value)}
                                            </a>
                                          ),
                                        },
                                      })}
                                    />
                                  ) : (
                                    <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-11">
                                      {ui.text(value)}
                                    </span>
                                  )}
                                  {row.credentials_status?.has_login_username ||
                                  row.credentials_status?.has_login_password ||
                                  row.credentials_status?.has_login_totp_secret ? (
                                    <button
                                      {...ui.dom({
                                        'data-s-ad6b8b950': '',
                                        type: 'button',
                                        className: 'btn btn-secondary btn-sm',
                                        title: $.t('admin.accounts.loginInfo.view'),
                                        'aria-label': $.t('admin.accounts.loginInfo.view'),
                                        onClick: ui.event(['stop'], () => {
                                          $.loginInfoAccount = row
                                        }),
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-ad6b8b950': '', name: 'key', size: 'sm' })}
                                        />
                                      }
                                    </button>
                                  ) : null}
                                  {$.accountDisplayEmail(row) ? (
                                    <span
                                      {...ui.dom({
                                        'data-s-ad6b8b950': '',
                                        className: 'views-admin-accounts-view__text-12',
                                        title:
                                          $.accountDisplayEmail(row) +
                                          (row.parent_chatgpt_account_id
                                            ? ' · ' + row.parent_chatgpt_account_id
                                            : ''),
                                      })}
                                    >
                                      {ui.text($.accountDisplayEmail(row))}
                                    </span>
                                  ) : null}
                                </div>
                              ),
                              'cell-notes': ({ value }: any) =>
                                value ? (
                                  <span
                                    {...ui.dom({
                                      'data-s-ad6b8b950': '',
                                      title: value,
                                      className: 'views-admin-accounts-view__text-13',
                                    })}
                                  >
                                    {ui.text(value)}
                                  </span>
                                ) : (
                                  <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-14">
                                    {'-'}
                                  </span>
                                ),
                              'cell-platform': ({ row }: any) => (
                                <div data-s-ad6b8b950="" className="account-platform-cell">
                                  {
                                    <PlatformTypeBadge
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        platform: row.platform,
                                        type: row.type,
                                        showType: false,
                                      })}
                                    />
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-ad6b8b950': '',
                                        className: [
                                          'account-expiry',
                                          `account-expiry--${$.getAccountExpiryState($.getAccountDisplayExpiry(row))}`,
                                        ],
                                      })}
                                    >
                                      {ui.text($.formatAccountExpiry($.getAccountDisplayExpiry(row)))}
                                    </span>
                                  }
                                  {row.auto_pause_on_expired && row.expires_at ? (
                                    <span data-s-ad6b8b950="" className="account-expiry-auto-pause">
                                      {ui.text($.t('admin.accounts.autoPauseOnExpired'))}
                                    </span>
                                  ) : null}
                                </div>
                              ),
                              'cell-type': ({ row }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-16">
                                  {
                                    <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-17">
                                      {
                                        <PlatformTypeBadge
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            platform: row.platform,
                                            type: row.type,
                                            showPlatform: false,
                                            authMode: $.getOpenAIAuthMode(row),
                                            planType: $.getAccountPlanType(row),
                                            privacyMode: row.extra?.privacy_mode || row.parent_privacy_mode,
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {$.getOpenAICompactMeta(row) ? (
                                    <div
                                      {...ui.dom({
                                        'data-s-ad6b8b950': '',
                                        className: [
                                          'views-admin-accounts-view__panel-27',
                                          $.getOpenAICompactMeta(row)?.className,
                                        ],
                                        title: $.getOpenAICompactTitle(row),
                                      })}
                                    >
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-ad6b8b950': '',
                                            className: [
                                              'views-admin-accounts-view__text-30',
                                              $.getOpenAICompactMeta(row)?.dotClass,
                                            ],
                                          })}
                                        />
                                      }
                                      {
                                        <span data-s-ad6b8b950="">
                                          {ui.text($.getOpenAICompactMeta(row)?.label)}
                                        </span>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              ),
                              'cell-subscription_tier': ({ row }: any) => (
                                <span data-s-ad6b8b950="" className="account-subscription-tier">
                                  {ui.text(
                                    row.subscription_tier ||
                                      $.t('admin.accounts.subscriptionTierUnrecognized'),
                                  )}
                                </span>
                              ),
                              'cell-capacity': ({ row }: any) => (
                                <AccountCapacityCell
                                  {...ui.props({ 'data-s-ad6b8b950': '', account: row })}
                                />
                              ),
                              'cell-model_fingerprint': ({ row }: any) => (
                                <ModelFingerprintCell
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    account: row,
                                    onOpen: $.handleFingerprint,
                                    onUpdate: $.updateFingerprint,
                                  })}
                                />
                              ),
                              'cell-status': ({ row }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-18">
                                  {
                                    <AccountStatusIndicator
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        account: row,
                                        onShowTempUnsched: $.handleShowTempUnsched,
                                      })}
                                    />
                                  }
                                </div>
                              ),
                              'cell-schedulable': ({ row }: any) => (
                                <button
                                  {...ui.dom({
                                    'data-s-ad6b8b950': '',
                                    type: 'button',
                                    className: [
                                      'account-schedule-toggle',
                                      {
                                        'account-schedule-toggle--enabled': row.schedulable,
                                      },
                                    ],
                                    disabled: $.togglingSchedulable === row.id,
                                    'aria-pressed': row.schedulable,
                                    'aria-busy': $.togglingSchedulable === row.id,
                                    'aria-label': row.schedulable
                                      ? $.t('admin.accounts.schedulableEnabled')
                                      : $.t('admin.accounts.schedulableDisabled'),
                                    title: row.schedulable
                                      ? $.t('admin.accounts.schedulableEnabled')
                                      : $.t('admin.accounts.schedulableDisabled'),
                                    onClick: () => {
                                      $.handleToggleSchedulable(row)
                                    },
                                  })}
                                >
                                  {
                                    <span
                                      data-s-ad6b8b950=""
                                      className="account-schedule-toggle__thumb"
                                      aria-hidden="true"
                                    />
                                  }
                                </button>
                              ),
                              'cell-today_stats': ({ row }: any) => (
                                <AccountTodayStatsCell
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    stats: $.todayStatsByAccountId[String(row.id)] ?? null,
                                    loading: $.todayStatsLoading,
                                    error: $.todayStatsError,
                                  })}
                                />
                              ),
                              'cell-groups': ({ row }: any) => (
                                <AccountGroupsCell
                                  {...ui.props({ 'data-s-ad6b8b950': '', groups: row.groups, maxDisplay: 4 })}
                                />
                              ),
                              'header-usage': ({ column }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-19">
                                  {<span data-s-ad6b8b950="">{ui.text(column.label)}</span>}
                                  {
                                    <HelpTooltip
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        content: $.t('admin.accounts.usageWindowsHint'),
                                        widthClass: 'w-72',
                                      })}
                                    />
                                  }
                                </div>
                              ),
                              'cell-usage': ({ row }: any) => (
                                <AccountUsageCell
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    account: row,
                                    todayStats: $.todayStatsByAccountId[String(row.id)] ?? null,
                                    todayStatsLoading: $.todayStatsLoading,
                                    manualRefreshToken: $.usageManualRefreshToken,
                                    batchedUsage: $.usageBatchByAccountId[String(row.id)] ?? null,
                                    batchedUsageError: $.usageBatchErrorByAccountId[String(row.id)] ?? null,
                                    batchedUsageLoading:
                                      $.usageBatchLoadingByAccountId[String(row.id)] === true,
                                    requestBatchedUsage: $.isDesktopViewport ? $.queueBatchedUsage : null,
                                    onAccountUpdated: $.handleAccountUpdated,
                                    onUsageLoaded: ($event: any) => {
                                      $.handleAccountUsageLoaded(row.id, $event)
                                    },
                                  })}
                                />
                              ),
                              'cell-proxy': ({ row }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-20">
                                  {row.proxy ? (
                                    <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-21">
                                      {
                                        <span
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__text-16"
                                        >
                                          {ui.text(row.proxy.name)}
                                        </span>
                                      }
                                      {row.proxy.country_code ? (
                                        <span
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__text-17"
                                        >
                                          {' ('}
                                          {ui.text(row.proxy.country_code)}
                                          {') '}
                                        </span>
                                      ) : null}
                                    </div>
                                  ) : (
                                    <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-14">
                                      {'-'}
                                    </span>
                                  )}
                                  {row.proxy && row.proxy.expires_at ? (
                                    <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-22">
                                      {
                                        <span
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__text-18"
                                        >
                                          {ui.text($.formatDateTime(row.proxy.expires_at))}
                                        </span>
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-ad6b8b950': '',
                                            className: $.proxyExpiryBadge(row.proxy),
                                          })}
                                        >
                                          {ui.text($.proxyExpiryText(row.proxy))}
                                        </span>
                                      }
                                    </div>
                                  ) : null}
                                  {row.proxy_fallback_origin_id ? (
                                    <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-23">
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-ad6b8b950': '',
                                            className: 'views-admin-accounts-view__text-19',
                                            title: $.t('admin.accounts.fallbackActiveTip', {
                                              origin: row.proxy_fallback_origin_name,
                                            }),
                                          })}
                                        >
                                          {ui.text($.t('admin.accounts.fallbackActive'))}
                                        </span>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            variant: 'ghost',
                                            className: 'views-admin-accounts-view__action-6',
                                            onClick: () => {
                                              $.onRevertFallback(row)
                                            },
                                          })}
                                        >
                                          {ui.text($.t('admin.accounts.revertProxy'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              ),
                              'cell-rate_multiplier': ({ row }: any) => (
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-20">
                                  {
                                    <span data-s-ad6b8b950="">
                                      {ui.text($.formatMultiplier(row.rate_multiplier ?? 1))}
                                      {'x'}
                                    </span>
                                  }
                                  {row.extra?.upstream_billing_rate_sync_enabled === true ? (
                                    <span
                                      {...ui.dom({
                                        'data-s-ad6b8b950': '',
                                        className: 'views-admin-accounts-view__text-21',
                                        'aria-label': $.t('admin.accounts.upstreamBilling.syncedRateTooltip'),
                                        title: $.t('admin.accounts.upstreamBilling.syncedRateTooltip'),
                                        'data-testid': 'account-rate-sync-indicator',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-ad6b8b950': '', name: 'sync', size: 'xs' })}
                                        />
                                      }
                                    </span>
                                  ) : null}
                                </span>
                              ),
                              'header-upstream_billing_rate': ({ column }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-23">
                                  {<span data-s-ad6b8b950="">{ui.text(column.label)}</span>}
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-ad6b8b950': '',
                                        onClick: ui.event(['stop'], () => {}),
                                      })}
                                    >
                                      {
                                        <HelpTooltip
                                          {...ui.props({
                                            'data-s-ad6b8b950': '',
                                            content: $.t('admin.accounts.upstreamBilling.trustWarning'),
                                            widthClass: 'w-80',
                                          })}
                                        />
                                      }
                                    </span>
                                  }
                                </div>
                              ),
                              'cell-upstream_billing_rate': ({ row }: any) => (
                                <UpstreamBillingRateCell
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    account: row,
                                    globalProbeEnabled: $.upstreamBillingProbeGloballyEnabled,
                                    now: $.upstreamBillingNow,
                                    probing: $.probingUpstreamBilling.has(row.id),
                                    onProbe: () => {
                                      $.handleProbeUpstreamBilling(row)
                                    },
                                  })}
                                />
                              ),
                              'cell-priority': ({ row }: any) => (
                                <AccountPriorityCell
                                  {...ui.props({
                                    'data-s-ad6b8b950': '',
                                    account: row,
                                    onUpdated: $.handleAccountUpdated,
                                    onError: $.appStore.showError,
                                  })}
                                />
                              ),
                              'header-scheduler_score': ({ column }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-19">
                                  {<span data-s-ad6b8b950="">{ui.text(column.label)}</span>}
                                  {
                                    <HelpTooltip
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        content: $.t('admin.accounts.schedulerScore.hint'),
                                        widthClass: 'w-80',
                                      })}
                                    />
                                  }
                                </div>
                              ),
                              'cell-scheduler_score': ({ row }: any) =>
                                $.getSchedulerScoreRows(row).length ? (
                                  <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-24">
                                    {ui.list($.getSchedulerScoreRows(row), (score) => (
                                      <div
                                        key={String(score.group_id)}
                                        {...ui.dom({
                                          'data-s-ad6b8b950': '',
                                          className: 'views-admin-accounts-view__panel-25',
                                          title: `${$.formatSchedulerScoreGroup(score)} / ${$.formatSchedulerScore(score.base_score)} / ${$.formatStickySchedulerScore(score)}`,
                                        })}
                                      >
                                        {
                                          <span
                                            data-s-ad6b8b950=""
                                            className="views-admin-accounts-view__text-22"
                                          >
                                            {ui.text($.formatSchedulerScoreGroup(score))}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-ad6b8b950=""
                                            className="views-admin-accounts-view__text-23"
                                          >
                                            {'/'}
                                          </span>
                                        }
                                        {
                                          <span data-s-ad6b8b950="">
                                            {ui.text($.formatSchedulerScore(score.base_score))}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-ad6b8b950=""
                                            className="views-admin-accounts-view__text-23"
                                          >
                                            {'/'}
                                          </span>
                                        }
                                        {
                                          <span
                                            data-s-ad6b8b950=""
                                            className="views-admin-accounts-view__text-24"
                                          >
                                            {ui.text($.formatStickySchedulerScore(score))}
                                          </span>
                                        }
                                      </div>
                                    ))}
                                  </div>
                                ) : (
                                  <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-14">
                                    {'-'}
                                  </span>
                                ),
                              'cell-last_used_at': ({ value }: any) => (
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-25">
                                  {ui.text($.formatRelativeTime(value))}
                                </span>
                              ),
                              'cell-created_at': ({ value }: any) => (
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-25">
                                  {ui.text($.formatDateTime(value))}
                                </span>
                              ),
                              'cell-actions': ({ row }: any) => (
                                <div data-s-ad6b8b950="" className="views-admin-accounts-view__panel-23">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.handleEdit(row)
                                        },
                                        className: 'views-admin-accounts-view__action-7',
                                      })}
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-ad6b8b950': '',
                                            className: 'views-admin-accounts-view__icon-5',
                                            fill: 'none',
                                            stroke: 'currentColor',
                                            viewBox: '0 0 24 24',
                                            strokeWidth: '1.5',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-ad6b8b950=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M16.862 4.487l1.687-1.688a1.875 1.875 0 112.652 2.652L10.582 16.07a4.5 4.5 0 01-1.897 1.13L6 18l.8-2.685a4.5 4.5 0 011.13-1.897l8.932-8.931zm0 0L19.5 7.125M18 14v4.75A2.25 2.25 0 0115.75 21H5.25A2.25 2.25 0 013 18.75V8.25A2.25 2.25 0 015.25 6H10"
                                            />
                                          }
                                        </svg>
                                      }
                                      {
                                        <span
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__text-28"
                                        >
                                          {ui.text($.t('common.edit'))}
                                        </span>
                                      }
                                    </LiquidButton>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.handleDelete(row)
                                        },
                                        className: 'views-admin-accounts-view__action-8',
                                      })}
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-ad6b8b950': '',
                                            className: 'views-admin-accounts-view__icon-5',
                                            fill: 'none',
                                            stroke: 'currentColor',
                                            viewBox: '0 0 24 24',
                                            strokeWidth: '1.5',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-ad6b8b950=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M14.74 9l-.346 9m-4.788 0L9.26 9m9.968-3.21c.342.052.682.107 1.022.166m-1.022-.165L18.16 19.673a2.25 2.25 0 01-2.244 2.077H8.084a2.25 2.25 0 01-2.244-2.077L4.772 5.79m14.456 0a48.108 48.108 0 00-3.478-.397m-12 .562c.34-.059.68-.114 1.022-.165m0 0a48.11 48.11 0 013.478-.397m7.5 0v-.916c0-1.18-.91-2.164-2.09-2.201a51.964 51.964 0 00-3.32 0c-1.18.037-2.09 1.022-2.09 2.201v.916m7.5 0a48.667 48.667 0 00-7.5 0"
                                            />
                                          }
                                        </svg>
                                      }
                                      {
                                        <span
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__text-28"
                                        >
                                          {ui.text($.t('common.delete'))}
                                        </span>
                                      }
                                    </LiquidButton>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-ad6b8b950': '',
                                        variant: 'ghost',
                                        onClick: ($event: any) => {
                                          $.openMenu(row, $event)
                                        },
                                        className: 'views-admin-accounts-view__action-9',
                                      })}
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-ad6b8b950': '',
                                            className: 'views-admin-accounts-view__icon-5',
                                            fill: 'none',
                                            viewBox: '0 0 24 24',
                                            stroke: 'currentColor',
                                            strokeWidth: '1.5',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-ad6b8b950=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M6.75 12a.75.75 0 11-1.5 0 .75.75 0 011.5 0zM12.75 12a.75.75 0 11-1.5 0 .75.75 0 011.5 0zM18.75 12a.75.75 0 11-1.5 0 .75.75 0 011.5 0z"
                                            />
                                          }
                                        </svg>
                                      }
                                      {
                                        <span
                                          data-s-ad6b8b950=""
                                          className="views-admin-accounts-view__text-28"
                                        >
                                          {ui.text($.t('common.more'))}
                                        </span>
                                      }
                                    </LiquidButton>
                                  }
                                </div>
                              ),
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </>
              ),
              pagination: () =>
                $.pagination.total > 0 ? (
                  <Pagination
                    {...ui.props({
                      'data-s-ad6b8b950': '',
                      page: $.pagination.page,
                      total: $.pagination.total,
                      pageSize: $.pagination.page_size,
                      onUpdatePage: $.handlePageChange,
                      onUpdatePageSize: $.handlePageSizeChange,
                    })}
                  />
                ) : null,
            },
          })}
        />
      }
      {
        <CreateAccountModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showCreate,
            proxies: $.proxies,
            groups: $.groups,
            onClose: () => {
              $.showCreate = false
            },
            onCreated: $.reload,
          })}
        />
      }
      {
        <EditAccountModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showEdit,
            account: $.edAcc,
            proxies: $.proxies,
            groups: $.groups,
            onClose: () => {
              $.showEdit = false
            },
            onUpdated: $.handleAccountUpdated,
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: !!$.loginInfoAccount,
            title: $.loginInfoAccount?.name || $.t('admin.accounts.loginInfo.title'),
            width: 'normal',
            onClose: () => {
              $.loginInfoAccount = null
            },
          })}
        >
          {$.loginInfoAccount ? (
            <AccountLoginFields
              key={$.loginInfoAccount.id}
              {...ui.props({ 'data-s-ad6b8b950': '', account: $.loginInfoAccount, readOnly: true })}
            />
          ) : null}
        </BaseDialog>
      }
      {
        <ReAuthAccountModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showReAuth,
            account: $.reAuthAcc,
            onClose: $.closeReAuthModal,
            onReauthorized: $.handleAccountUpdated,
          })}
        />
      }
      {
        <AccountTestModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showTest,
            account: $.testingAcc,
            onClose: $.closeTestModal,
          })}
        />
      }
      {$.bulkFingerprintTargets.length ? (
        <BulkFingerprintModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            targets: $.bulkFingerprintTargets,
            onClose: () => {
              $.bulkFingerprintTargets = []
            },
            onSaved: $.removeSelectedAccounts,
          })}
        />
      ) : null}
      {
        <ModelFingerprintModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: !!$.fingerprintAcc,
            account: $.fingerprintAcc,
            onClose: () => {
              $.fingerprintAcc = null
            },
            onUpdate: $.updateFingerprint,
          })}
        />
      }
      {
        <AccountStatsModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showStats,
            account: $.statsAcc,
            onClose: $.closeStatsModal,
          })}
        />
      }
      {
        <ScheduledTestsPanel
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showSchedulePanel,
            accountId: $.scheduleAcc?.id ?? null,
            modelOptions: $.scheduleModelOptions,
            onClose: $.closeSchedulePanel,
          })}
        />
      }
      {
        <AccountActionMenu
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.menu.show,
            account: $.menu.acc,
            anchorRect: $.menu.anchorRect,
            onClose: () => {
              $.menu.show = false
            },
            onTest: $.handleTest,
            onFingerprint: $.handleFingerprint,
            onStats: $.handleViewStats,
            onSchedule: $.handleSchedule,
            onDuplicate: $.handleDuplicateAccount,
            onReauth: $.handleReAuth,
            onRefreshToken: $.handleRefresh,
            onRecoverState: $.handleRecoverState,
            onResetQuota: $.handleResetQuota,
            onSetPrivacy: $.handleSetPrivacy,
            onCreateSparkShadow: $.handleCreateSparkShadow,
          })}
        />
      }
      {
        <SyncFromCrsModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showSync,
            onClose: () => {
              $.showSync = false
            },
            onSynced: $.reload,
          })}
        />
      }
      {
        <ImportDataModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showImportData,
            onClose: () => {
              $.showImportData = false
            },
            onImported: $.handleDataImported,
          })}
        />
      }
      {
        <BulkEditAccountModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showBulkEdit,
            accountIds: $.selIds,
            upstreamAccountId: $.bulkEditTarget?.upstreamAccountId,
            upstreamAccountType: $.bulkEditTarget?.upstreamAccountType,
            upstreamAccountPlatform: $.bulkEditTarget?.upstreamAccountPlatform,
            selectedPlatforms: $.selPlatforms,
            selectedTypes: $.selTypes,
            selectedTiers: $.selTiers,
            target: $.bulkEditTarget ?? undefined,
            proxies: $.proxies,
            groups: $.groups,
            onClose: () => {
              $.showBulkEdit = false
            },
            onUpdated: $.handleBulkUpdated,
          })}
        />
      }
      {
        <TempUnschedStatusModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showTempUnsched,
            account: $.tempUnschedAcc,
            onClose: () => {
              $.showTempUnsched = false
            },
            onReset: $.handleTempUnschedReset,
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showDeleteDialog,
            title: $.t('admin.accounts.deleteAccount'),
            message: $.t('admin.accounts.deleteConfirm', {
              name: $.deletingAcc?.name,
            }),
            confirmText: $.t('common.delete'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.confirmDelete,
            onCancel: () => {
              $.showDeleteDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showCreateShadowDialog,
            title: $.t('admin.accounts.createSparkShadow'),
            message: $.t('admin.accounts.createSparkShadowConfirm', {
              name: $.creatingShadowAcc?.name,
            }),
            onConfirm: $.confirmCreateSparkShadow,
            onCancel: () => {
              $.showCreateShadowDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showExportDataDialog,
            title: $.t('admin.accounts.dataExport'),
            message: $.t('admin.accounts.dataExportConfirmMessage'),
            confirmText: $.t('admin.accounts.dataExportConfirm'),
            cancelText: $.t('common.cancel'),
            onConfirm: $.handleExportData,
            onCancel: () => {
              $.showExportDataDialog = false
            },
          })}
        >
          {
            <label data-s-ad6b8b950="" className="views-admin-accounts-view__label">
              {
                <input
                  {...ui.dom(
                    {
                      'data-s-ad6b8b950': '',
                      type: 'checkbox',
                      className: 'views-admin-accounts-view__field-3',
                    },
                    ui.control(
                      'input',
                      'checkbox',
                      $.includeProxyOnExport,
                      ($next: any) => {
                        $.includeProxyOnExport = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
              {<span data-s-ad6b8b950="">{ui.text($.t('admin.accounts.dataExportIncludeProxies'))}</span>}
            </label>
          }
        </ConfirmDialog>
      }
      {
        <ErrorPassthroughRulesModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showErrorPassthrough,
            onClose: () => {
              $.showErrorPassthrough = false
            },
          })}
        />
      }
      {
        <TLSFingerprintProfilesModal
          {...ui.props({
            'data-s-ad6b8b950': '',
            show: $.showTLSFingerprintProfiles,
            onClose: () => {
              $.showTLSFingerprintProfiles = false
            },
          })}
        />
      }
      {
        <TotpStepUpDialog
          {...ui.props({
            'data-s-ad6b8b950': '',
            className: 'account-export-step-up',
            controller: $.accountExportStepUp,
          })}
        />
      }
    </AppLayout>
  )
})
