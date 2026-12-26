import ColumnPicker from '@/components/common/ColumnPicker'
import { shallowRef as handleRef } from '@/ui/state'
import { AccountConcurrency, AccountDeadline, AccountIdentity, AccountLastUsed, getAccountExpiryState } from '@/components/admin/account/AccountTableCells'
import BatchAddAccounts from '@/components/admin/account/BatchAddAccounts'
import { LiquidBadge, LiquidButton, LiquidCheckboxField, LiquidSwitch } from '@/components/liquid'
import PlatformIcon from '@/components/common/PlatformIcon'
import { selectedAccountIds } from '@/utils/accountSelection'
import { formatDateValue } from '@/utils/datetime'
import { ref, reactive, computed, onMounted, onUnmounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { adminAPI } from '@/api/admin'
import { useTableLoader } from '@/composables/useTableLoader'
import { useSwipeSelect, type SwipeSelectVirtualContext } from '@/composables/useSwipeSelect'
import { useTableSelection } from '@/composables/useTableSelection'
import { useStepUp, isStepUpBlocked, isStepUpCancelled, stepUpBlockReason } from '@/composables/useStepUp'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import DataTable from '@/components/common/DataTable'
import HelpTooltip from '@/components/common/HelpTooltip'
import AccountRowDetails from '@/components/admin/account/AccountRowDetails'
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
import SubscriptionRenewalDialog from '@/components/admin/account/SubscriptionRenewalDialog'
import AccountStatusIndicator from '@/components/account/AccountStatusIndicator'
import AccountUsageCell from '@/components/account/AccountUsageCell'
import AccountPriorityCell from '@/components/account/AccountPriorityCell'
import AccountTodayStatsCell from '@/components/account/AccountTodayStatsCell'
import { GroupSwatch } from '@/components/admin/group/GroupColor'
import UpstreamBillingRateCell from '@/components/account/UpstreamBillingRateCell'
import PlatformTypeBadge from '@/components/common/PlatformTypeBadge'
import Icon from '@/components/icons/Icon'
import { formatDateTime } from '@/utils/format'
import { proxyExpiryBadgeVariant, proxyExpiryLabelKey } from '@/utils/proxyExpiry'
import { extractApiErrorMessage } from '@/utils/apiError'
import { sanitizeUrl } from '@/utils/url'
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
  UpstreamBillingProbeSnapshot,
} from '@/types'
import './AccountsView.css'

import * as ui from '@/ui/view'

function downloadAccountFile(content: string, filename: string, type: string) {
  const url = URL.createObjectURL(new Blob([content], { type: type + ';charset=utf-8' }))
  try {
    const link = document.createElement('a')
    link.href = url
    link.download = filename
    link.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 1000)
  }
}

export default ui.view('AccountsView', [], [], [], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()

  const proxies = ref<AccountProxy[]>([])
  const groups = ref<AdminGroup[]>([])
  const accountTableRef = ref<HTMLElement | null>(null)
  const dataTableRef = handleRef<React.ComponentRef<typeof DataTable> | null>(null)
  type AccountBulkEditTarget = {
    mode: 'selected'
    accountIds: string[]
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
  const renewalAccount = ref<Account | null>(null)
  const showSync = ref(false)
  const showImportData = ref(false)
  type ExportFormat = 'original' | 'config'
  const exportRequest = handleRef<{ format: ExportFormat; ids: string[] } | null>(null)
  const archiveRequest = ref<string[] | null>(null)
  const archiving = ref(false)
  const showBulkEdit = ref(false)
  const bulkEditTarget = ref<AccountBulkEditTarget | null>(null)
  const showTempUnsched = ref(false)
  const showArchiveDialog = ref(false)
  const showReAuth = ref(false)
  const edAcc = ref<Account | null>(null)
  const tempUnschedAcc = ref<Account | null>(null)
  const archivingAcc = ref<Account | null>(null)
  const reAuthAcc = ref<Account | null>(null)
  const togglingSchedulable = ref<string | null>(null)
  const openMenuId = ref<string | null>(null)
  const exportingData = ref(false)
  const probingUpstreamBilling = reactive(new Set<string>())
  const upstreamBillingNow = ref(Date.now())

  const showBulkActions = ref(false)
  const expandedAccountId = ref<string | null>(null)
  const toggleDetails = (id: string) => {
    expandedAccountId.value = expandedAccountId.value === id ? null : id
  }

  const DEFAULT_HIDDEN_COLUMNS = [
    'id', 'platform', 'type', 'today_stats', 'proxy', 'priority',
    'scheduler_score', 'rate_multiplier', 'upstream_billing_rate', 'created_at', 'notes',
  ]
  const hiddenColumns = reactive(new Set(DEFAULT_HIDDEN_COLUMNS))
  const HIDDEN_COLUMNS_KEY = 'account-hidden-columns:compact-v3'
  const ACCOUNT_SORT_STORAGE_KEY = 'account-table-sort:compact'
  type AccountSortOrder = 'asc' | 'desc'
  type AccountSortState = {
    sort_by: string
    sort_order: AccountSortOrder
  }
  const ACCOUNT_SORTABLE_KEYS = new Set([
    'id',
    'name',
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

  const queryingUsage = reactive(new Set<string>())
  const queryUsage = async (account: Account) => {
    const id = account.id
    if (queryingUsage.has(id)) return
    queryingUsage.add(id)
    try {
      const usage = await adminAPI.accounts.getUsage(id, 'active', true)
      if (!accounts.value.some(row => row.id === id)) return
      // A passive batch already in flight must not overwrite the fresh snapshot.
      pendingUsageBatchIds.delete(id)
      usageBatchRequestTokenByAccountId.value[id] = ++usageBatchRequestToken
      usageBatchCache.set(id, { data: usage, ts: Date.now() })
      setUsageBatchLoading(id, false)
      setUsageBatchState(id, usage, null)
      if (openMenuId.value === id) openMenuId.value = null
    } catch {
      appStore.showError(t('admin.accounts.usageError'))
    } finally {
      queryingUsage.delete(id)
    }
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
      const current = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      const recent = current ?? localStorage.getItem('account-hidden-columns:compact-v2')
      const saved = recent ?? localStorage.getItem('account-hidden-columns:compact')
      if (!saved) return
      const keys = JSON.parse(saved)
      if (!Array.isArray(keys) || !keys.every(key => typeof key === 'string')) return
      hiddenColumns.clear()
      if (current === null) hiddenColumns.add('platform')
      for (const key of keys) {
        if (key === 'subscription_tier') continue
        if (recent === null && (key === 'capacity' || key === 'schedulable')) continue
        hiddenColumns.add(key === 'subscription_deadline_at' ? 'expires_at' : key)
      }
    } catch (e) {
      console.error('Failed to load saved columns:', e)
    }
  }

  const saveColumnsToStorage = () => {
    try {
      localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify([...hiddenColumns]))
    } catch (e) {
      console.error('Failed to save columns:', e)
    }
  }

  if (typeof window !== 'undefined') {
    loadSavedColumns()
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
    // Keep every load path, including sorting, aligned with the current column visibility.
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
    selectedIds: selIds,
    allVisibleSelected,
    isSelected,
    setSelectedIds,
    select,
    deselect,
    toggle: toggleSel,
    clear: clearSelection,
    removeMany: removeSelectedAccounts,
    toggleVisible,
    batchUpdate,
  } = useTableSelection<Account>({
    rows: accounts,
    getId: (account) => account.id,
  })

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

  const isFirstLoad = ref(true)

  const load = async () => {
    const requestParams = params as any
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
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
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    pendingTodayStatsRefresh.value = false
    await baseReload()
    await refreshTodayStatsBatch()
  }

  const debouncedReload = () => {
    clearSelection()
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    pendingTodayStatsRefresh.value = true
    baseDebouncedReload()
  }

  const handlePageChange = (page: number) => {
    clearSelection()
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    pendingTodayStatsRefresh.value = true
    baseHandlePageChange(page)
  }

  const handlePageSizeChange = (size: number) => {
    clearSelection()
    syncAccountListDerivedParams()
    hasPendingListSync.value = false
    pendingTodayStatsRefresh.value = true
    baseHandlePageSizeChange(size)
  }

  const handleSort = (key: string, order: AccountSortOrder) => {
    clearSelection()
    sortState.sort_by = key
    sortState.sort_order = order
    const requestParams = params as any
    requestParams.sort_by = key
    requestParams.sort_order = order
    syncAccountListDerivedParams()
    pagination.page = 1
    hasPendingListSync.value = false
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
    removeSelectedAccounts(selIds.value.filter((id) => !visibleIDs.has(id)))
    if (expandedAccountId.value && !visibleIDs.has(expandedAccountId.value)) expandedAccountId.value = null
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

  const syncAccountRefs = (nextAccount: Account) => {
    if (edAcc.value?.id === nextAccount.id) edAcc.value = nextAccount
    if (reAuthAcc.value?.id === nextAccount.id) reAuthAcc.value = nextAccount
    if (tempUnschedAcc.value?.id === nextAccount.id) tempUnschedAcc.value = nextAccount
    if (archivingAcc.value?.id === nextAccount.id) archivingAcc.value = nextAccount
  }

  const handleManualRefresh = async () => {
    await load()
    // Force usage cells to refetch /usage on explicit user refresh.
    usageManualRefreshToken.value += 1
  }

  const syncPendingListChanges = async () => {
    hasPendingListSync.value = false
    await load()
    // Keep behavior consistent with manual refresh.
    usageManualRefreshToken.value += 1
  }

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
      { key: 'name', label: t('admin.accounts.account'), sortable: true },
      { key: 'id', label: t('admin.accounts.columns.id'), sortable: true },
      { key: 'platform', label: t('admin.accounts.columns.platform'), sortable: false },
      { key: 'type', label: t('admin.accounts.columns.type'), sortable: false },
      { key: 'status', label: t('admin.accounts.columns.status'), sortable: false },
      { key: 'schedulable', label: t('admin.accounts.columns.schedulable'), sortable: true },
      { key: 'concurrency', label: t('admin.accounts.columns.concurrency'), sortable: false },
      { key: 'today_stats', label: t('admin.accounts.columns.todayStats'), sortable: false },
      { key: 'usage', label: t('admin.accounts.columns.usage'), sortable: false },
    ]
    if (!authStore.isSimpleMode) {
      c.push({ key: 'groups', label: t('admin.accounts.columns.groups'), sortable: false })
    }
    c.push(
      { key: 'last_used_at', label: t('admin.accounts.columns.lastUsed'), sortable: true },
      { key: 'expires_at', label: t('admin.accounts.expiresAt'), sortable: false },
      { key: 'proxy', label: t('admin.accounts.columns.proxy'), sortable: false },
      { key: 'priority', label: t('admin.accounts.columns.priority'), sortable: true },
      { key: 'scheduler_score', label: t('admin.accounts.columns.schedulerScore'), sortable: false },
      { key: 'rate_multiplier', label: t('admin.accounts.columns.billingRateMultiplier'), sortable: true },
      {
        key: 'upstream_billing_rate',
        label: t('admin.accounts.columns.upstreamBillingRate'),
        sortable: true,
      },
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

  const scheduleSwitch = (row: Account) => (
    <LiquidSwitch
      checked={!row.fingerprint_cooldown && row.schedulable}
      disabled={!!row.fingerprint_cooldown || row.quota_exhausted || togglingSchedulable.value === row.id}
      aria-label={t('admin.accounts.columns.schedulable') + ' ' + row.name}
      title={row.fingerprint_cooldown ? t('admin.accounts.monitor.testsPaused')
        : row.quota_exhausted ? t('admin.accounts.quotaExhausted')
        : t(row.schedulable ? 'admin.accounts.schedulableEnabled' : 'admin.accounts.schedulableDisabled')}
      onCheckedChange={() => handleToggleSchedulable(row)}
    />
  )

  const handleEdit = (a: Account) => {
    if (expandedAccountId.value === a.id) expandedAccountId.value = null
    edAcc.value = a
    showEdit.value = true
  }
  const toggleSelectAllVisible = (event: Event) => {
    const target = event.target as HTMLInputElement
    toggleVisible(target.checked)
  }
  const selectedOnPage = () => selectedAccountIds(selIds.value, accounts.value)
  const confirmBulkArchive = () => {
    const ids = selectedOnPage()
    if (ids.length) archiveRequest.value = ids
  }
  const handleBulkArchive = async () => {
    const accountIds = archiveRequest.value
    if (!accountIds?.length || archiving.value) return
    archiveRequest.value = null
    archiving.value = true
    try {
      const result = await adminAPI.accounts.batchArchive(accountIds)
      if (result.failed > 0) {
        appStore.showError(
          t('admin.accounts.bulkActions.partialSuccess', {
            success: result.success,
            failed: result.failed,
          }),
        )
        setSelectedIds(result.failed_ids?.length ? result.failed_ids : accountIds)
      } else {
        appStore.showSuccess(t('admin.accounts.bulkActions.archiveSuccess', { count: result.success }))
        clearSelection()
      }
      await reload()
    } catch {
      appStore.showError(t('admin.accounts.bulkActions.archiveFailed'))
    } finally {
      archiving.value = false
    }
  }

  const updateSchedulableInList = (accountIds: string[], schedulable: boolean) => {
    if (accountIds.length === 0) return
    const idSet = new Set(accountIds)
    accounts.value = accounts.value.map((account) =>
      idSet.has(account.id) ? { ...account, schedulable: schedulable && !account.fingerprint_cooldown && !account.quota_exhausted } : account,
    )
  }
  const openBulkEditSelected = () => {
    const ids = selectedOnPage()
    if (!ids.length) return
    const upstreamAccount = accounts.value.find((account) => account.id === ids[0])
    bulkEditTarget.value = {
      mode: 'selected',
      accountIds: ids,
      upstreamAccountId: ids[0],
      upstreamAccountType: upstreamAccount?.type,
      upstreamAccountPlatform: upstreamAccount?.platform,
      selectedPlatforms: [...selPlatforms.value],
      selectedTypes: [...selTypes.value],
      selectedTiers: [...selTiers.value],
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
    clearSelection()
    void loadDependencies()
    reload()
  }
  const ACCOUNT_UNGROUPED_GROUP_QUERY_VALUE = 'ungrouped'
  const ACCOUNT_SUBSCRIPTION_TIER_UNRECOGNIZED_QUERY_VALUE = '__unrecognized__'
  const buildAccountQueryFilters = () => ({
    platform: params.platform || '',
    type: params.type || '',
    status: params.status || '',
    group: params.group || '',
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

      if (filters.status === 'cooldown') {
        if (!account.fingerprint_cooldown) return false
      } else if (account.fingerprint_cooldown) {
        return false
      } else if (filters.status === 'active') {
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
      if (openMenuId.value === mergedAccount.id) openMenuId.value = null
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
    for (const row of accounts.value) {
      if (row.parent_account_id === updatedAccount.id && row.expires_at !== updatedAccount.expires_at) {
        patchAccountInList({ ...row, expires_at: updatedAccount.expires_at })
      }
    }
  }
  const openExportDataDialog = (format: ExportFormat) => {
    const ids = selectedOnPage()
    if (exportingData.value || !ids.length) return
    exportRequest.value = { format, ids }
  }
  const handleExportData = async () => {
    const request = exportRequest.value
    if (!request || exportingData.value) return
    const { ids, format } = request
    exportRequest.value = null
    exportingData.value = true
    try {
      const timestamp = formatDateValue(new Date(), 'YYYYMMDDHHmmss')
      if (format === 'original') {
        const result = await accountExportStepUp.run(() => adminAPI.accounts.exportSelected('original', ids))
        if (!result.exported || !result.text) {
          appStore.showWarning(t('admin.accounts.bulkActions.noOriginal'))
          return
        }
        downloadAccountFile(result.text, 'easyapi-login-' + timestamp + '.txt', 'text/plain')
        if (result.skipped) {
          appStore.showWarning(t('admin.accounts.bulkActions.originalSkipped', {
            exported: result.exported, skipped: result.skipped,
          }))
          return
        }
      } else {
        const payload = await accountExportStepUp.run(() => adminAPI.accounts.exportSelected('config', ids))
        if (!payload.accounts.length) {
          appStore.showWarning(t('admin.accounts.bulkActions.noConfig'))
          return
        }
        const config = { type: payload.type, version: payload.version, accounts: payload.accounts }
        downloadAccountFile(JSON.stringify(config, null, 2), 'easyapi-accounts-' + timestamp + '.json', 'application/json')
        if (payload.skipped_shadows) {
          appStore.showWarning(t('admin.accounts.dataExportedSkippedShadows', { count: payload.skipped_shadows }))
          return
        }
      }
      appStore.showSuccess(t('admin.accounts.dataExported'))
    } catch (error) {
      if (isStepUpCancelled(error)) return
      if (isStepUpBlocked(error)) {
        appStore.showError(stepUpBlockReason(error) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
          ? t('stepUp.adminApiKeyForbidden') : t('stepUp.notEnabled'))
      } else {
        appStore.showError(t('admin.accounts.dataExportFailed'))
      }
    } finally {
      exportingData.value = false
    }
  }
  const accountExportStepUp = useStepUp()
  const closeReAuthModal = () => {
    showReAuth.value = false
    reAuthAcc.value = null
  }
  const handleReAuth = (a: Account) => {
    reAuthAcc.value = a
    showReAuth.value = true
  }
  const handleRefresh = async (a: Account) => {
    try {
      const updated = await adminAPI.accounts.refreshCredentials(a.id)
      patchAccountInList(updated)
    } catch (error) {
      console.error('Failed to refresh credentials:', error)
    }
  }
  const handleRecoverState = async (a: Account) => {
    try {
      const updated = await adminAPI.accounts.recoverState(a.id)
      patchAccountInList(updated)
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
  const handleArchive = (a: Account) => {
    archivingAcc.value = a
    showArchiveDialog.value = true
  }
  const confirmArchive = async () => {
    if (!archivingAcc.value) return
    try {
      const id = archivingAcc.value.id
      await adminAPI.accounts.archive(id)
      setSelectedIds(selIds.value.filter(selected => selected !== id))
      appStore.showSuccess(t('admin.accounts.accountArchived'))
      showArchiveDialog.value = false
      archivingAcc.value = null
      reload()
    } catch (error) {
      appStore.showError(t('admin.accounts.failedToArchive'))
    }
  }
  const handleToggleSchedulable = async (a: Account) => {
    const nextSchedulable = !a.schedulable
    togglingSchedulable.value = a.id
    try {
      const updated = await adminAPI.accounts.setSchedulable(a.id, nextSchedulable)
      updateSchedulableInList([a.id], updated?.schedulable ?? nextSchedulable)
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
  }
  // 所绑定代理的有效期(逻辑同 /admin/proxies,见 utils/proxyExpiry)
  const proxyExpiryBadge = (p: AccountProxy) => proxyExpiryBadgeVariant(p.expires_at, p.status)
  const proxyExpiryText = (p: AccountProxy): string => {
    const { key, params } = proxyExpiryLabelKey(p.expires_at, p.status)
    return params ? t(key, params) : t(key)
  }

  // 表格滚动时关闭行操作菜单，保留弹窗内部的滚动。
  const handleScroll = (event: Event) => {
    if (openMenuId.value == null) return
    if (event.target instanceof Element && event.target.closest('[role="dialog"], [role="alertdialog"]')) return
    openMenuId.value = null
  }

  const loadDependencies = async () => {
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
    await loadDependencies()
    window.addEventListener('scroll', handleScroll, true)
  })

  onUnmounted(() => {
    if (usageBatchFlushTimer !== null) {
      clearTimeout(usageBatchFlushTimer)
      usageBatchFlushTimer = null
    }
    pendingUsageBatchIds.clear()
    window.removeEventListener('scroll', handleScroll, true)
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
    t,
    selIds,
    toggleableColumns,
    toggleColumn,
    isColumnVisible,
    params,
    groups,
    debouncedReload,
    syncPendingListChanges,
    hasPendingListSync,
    pagination,
    cols,
    accounts,
    handleSort,
    ACCOUNT_SORT_STORAGE_KEY,
    allVisibleSelected,
    toggleSelectAllVisible,
    isSelected,
    toggleSel,
    expandedAccountId,
    toggleDetails,
    accountHomepageUrl,
    renewalAccount,
    getOpenAIAuthMode,
    getAccountPlanType,
    getOpenAICompactMeta,
    getOpenAICompactTitle,
    handleShowTempUnsched,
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
    upstreamBillingNow,
    probingUpstreamBilling,
    handleProbeUpstreamBilling,
    appStore,
    getSchedulerScoreRows,
    formatSchedulerScoreGroup,
    formatSchedulerScore,
    formatStickySchedulerScore,
    handleEdit,
    handleArchive,
    handlePageChange,
    handlePageSizeChange,
    proxies,
    reload,
    showEdit,
    edAcc,
    showReAuth,
    reAuthAcc,
    closeReAuthModal,
    openMenuId,
    queryUsage,
    queryingUsage,
    handleReAuth,
    handleRefresh,
    handleRecoverState,
    handleResetQuota,
    handleSetPrivacy,
    showSync,
    showImportData,
    handleDataImported,
    showBulkEdit,
    bulkEditTarget,
    handleBulkUpdated,
    showTempUnsched,
    tempUnschedAcc,
    handleTempUnschedReset,
    showArchiveDialog,
    archivingAcc,
    confirmArchive,
    handleExportData,
    accountExportStepUp,
  })

  const renderUsage = (row: Account) => (
    <AccountUsageCell
      account={row}
      compact
      todayStats={$.todayStatsByAccountId[row.id] ?? null}
      todayStatsLoading={$.todayStatsLoading}
      manualRefreshToken={$.usageManualRefreshToken}
      batchedUsage={$.usageBatchByAccountId[row.id] ?? null}
      batchedUsageError={$.usageBatchErrorByAccountId[row.id] ?? null}
      batchedUsageLoading={$.usageBatchLoadingByAccountId[row.id] === true}
      requestBatchedUsage={$.isDesktopViewport ? $.queueBatchedUsage : null}
      onUsageLoaded={(usage: AccountUsageInfo) => $.handleAccountUsageLoaded(row.id, usage)}
    />
  )

  const renderDetails = ({ row }: { row: Account }) => (
    <AccountRowDetails key={row.id} account={row} refreshToken={$.usageManualRefreshToken}
      usage={$.usageBatchByAccountId[row.id]} onUpdated={$.handleAccountUpdated} onEdit={$.handleEdit}
    />
  )

  return () => (
    <AppLayout data-s-ad6b8b950="">
      {
        <AdminPageLayout
          {...ui.props({
            'data-s-ad6b8b950': '',
            slots: {
              actions: () => (
                <>
                <AccountTableActions
                  {...ui.props({
                    'data-s-ad6b8b950': '',
                    loading: $.loading,
                    onRefresh: $.handleManualRefresh,
                    onCreate: () => {
                      $.showCreate = true
                    },
                    slots: {
                      before: () => $.selIds.length === 0 && (
                        <LiquidButton type="button" variant={showBulkActions.value ? 'secondary' : 'outline'}
                          aria-expanded={showBulkActions.value} onClick={() => { showBulkActions.value = !showBulkActions.value }}>
                          {t('admin.accounts.bulkActions.toggle')}
                        </LiquidButton>
                      ),
                      beforeCreate: () => (
                        <>
                          <ColumnPicker columns={$.toggleableColumns} isVisible={$.isColumnVisible} onToggle={$.toggleColumn} />
                          <BatchAddAccounts groups={$.groups} proxies={$.proxies} onCreated={$.reload} />
                        </>
                      ),
                      after: () => (
                        <LiquidButton type="button" variant="outline"
                          title={t('admin.accounts.syncFromCrs')} aria-label={t('admin.accounts.syncFromCrs')}
                          onClick={() => { $.showSync = true }}>
                          <Icon name="sync" size="sm" />
                          <span className="max-md:hidden">{t('admin.accounts.syncFromCrs')}</span>
                          <span className="md:hidden">CRS</span>
                        </LiquidButton>
                      ),
                    },
                  })}
                />
                </>
              ),
              summary: () => (showBulkActions.value || $.selIds.length > 0) && (
                <AccountBulkActionsBar
                  hasSelection={$.selIds.length > 0}
                  busy={$.loading || archiving.value || exportingData.value}
                  onArchive={confirmBulkArchive}
                  onEditSelected={openBulkEditSelected}
                  onExportOriginal={() => openExportDataDialog('original')}
                  onExportConfig={() => openExportDataDialog('config')}
                  onImport={() => { $.showImportData = true }}
                />
              ),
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
                            className: 'views-admin-accounts-view__action-4',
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
              default: () => (
                <>
                  {
                    <div
                      {...ui.dom({
                        ref: ctx.attach('accountTableRef', accountTableRef),
                        className: 'account-list flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden',
                      })}
                    >
                      {
                        <DataTable
                          {...ui.props({
                            'data-s-ad6b8b950': '',
                            ref: ctx.attach('dataTableRef', dataTableRef),
                            columns: $.cols,
                            data: $.accounts,
                            loading: $.loading,
                            rowKey: 'id',
                            serverSideSort: true,
                            onSort: $.handleSort,
                            defaultSortKey: 'name',
                            defaultSortOrder: 'asc',
                            sortStorageKey: $.ACCOUNT_SORT_STORAGE_KEY,
                            estimateRowHeight: 68,
                            expandableActions: false,
                            overscan: 5,
                            virtualizeThreshold: 50,
                            expandedRowKey: $.expandedAccountId,
                            slots: {
                              'row-details': renderDetails,
                              'header-select': () => (
                                <div className="flex justify-end">
                                  <LiquidCheckboxField type="checkbox" checked={$.allVisibleSelected}
                                    aria-label={$.t('common.selectAll')}
                                    onClick={ui.event(['stop'], () => {})} onNativeChange={$.toggleSelectAllVisible} />
                                </div>
                              ),
                              'cell-select': ({ row }: { row: Account }) => (
                                <div className="flex items-center gap-2">
                                  <LiquidButton type="button" variant="ghost" size="sm" className="size-7 p-0"
                                    aria-expanded={$.expandedAccountId === row.id}
                                    aria-controls={$.expandedAccountId === row.id ? `account-details-${row.id}` : undefined}
                                    aria-label={$.t($.expandedAccountId === row.id ? 'common.collapse' : 'common.expand') + ' ' + row.name}
                                    onClick={() => $.toggleDetails(row.id)}>
                                    <Icon name={$.expandedAccountId === row.id ? 'chevronDown' : 'chevronRight'} size="xs" />
                                  </LiquidButton>
                                  <LiquidCheckboxField type="checkbox" checked={$.isSelected(row.id)}
                                    aria-label={row.name} onNativeChange={() => $.toggleSel(row.id)} />
                                </div>
                              ),
                              'cell-id': ({ value }: any) => (
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-10">
                                  {'#'}
                                  {ui.text(value)}
                                </span>
                              ),
                              'cell-name': ({ row }: { row: Account }) => {
                                return (
                                  <div className="flex items-center gap-2">
                                    <AccountIdentity row={row} />
                                    {row.type !== 'apikey' && (row.credentials_status?.has_login_username || row.credentials_status?.has_login_password ||
                                      row.credentials_status?.has_login_totp_secret) && (
                                      <LiquidButton type="button" variant="ghost" size="sm" className="size-7 p-0"
                                        title={$.t('admin.accounts.loginInfo.view')} aria-label={$.t('admin.accounts.loginInfo.view')}
                                        onClick={() => { $.expandedAccountId = row.id }}>
                                        <Icon name="key" size="xs" />
                                      </LiquidButton>
                                    )}
                                  </div>
                                )
                              },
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
                              'cell-platform': ({ row }: { row: Account }) => {
                                const homepage = $.accountHomepageUrl(row)
                                return (
                                  <div className="grid justify-items-start gap-1">
                                    <div className="flex items-center gap-1.5">
                                      <span className="account-list__platform" title={row.platform} aria-label={row.platform}>
                                        <PlatformIcon platform={row.platform} size="sm" />
                                      </span>
                                      {homepage && (
                                        <a href={homepage} target="_blank" rel="noopener noreferrer" className="account-list__platform"
                                          title={homepage} aria-label={homepage}>
                                          <Icon name="link" size="xs" />
                                        </a>
                                      )}
                                    </div>
                                  </div>
                                )
                              },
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
                              'cell-expires_at': ({ row }: { row: Account }) => (
                                <div className="flex items-center gap-1 whitespace-nowrap tabular-nums">
                                  <AccountDeadline row={row} />
                                  {!row.parent_account_id && (
                                    <LiquidButton type="button" size="sm" variant="ghost" className="size-7 p-0"
                                      title={$.t('admin.accounts.renewAction')} aria-label={$.t('admin.accounts.renewAction')}
                                      onClick={() => { $.renewalAccount = row }}>
                                      <Icon name="calendar" size="xs" />
                                    </LiquidButton>
                                  )}
                                </div>
                              ),
                              'cell-concurrency': AccountConcurrency,
                              'cell-status': ({ row }: { row: Account }) => (
                                <AccountStatusIndicator account={row} compact onShowTempUnsched={$.handleShowTempUnsched} />
                              ),
                              'cell-schedulable': ({ row }: { row: Account }) => scheduleSwitch(row),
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
                              'cell-groups': ({ row }: { row: Account }) => (
                                row.groups?.length ? (
                                  <div className="flex max-w-24 flex-wrap items-center gap-1">
                                    {row.groups.map(group => <GroupSwatch key={group.id} group={group} />)}
                                  </div>
                                ) : '—'
                              ),
                              'cell-usage': ({ row }: { row: Account }) => renderUsage(row),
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
                                      {$.proxyExpiryBadge(row.proxy) ? (
                                        <LiquidBadge size="sm" variant={$.proxyExpiryBadge(row.proxy)!}>
                                          {ui.text($.proxyExpiryText(row.proxy))}
                                        </LiquidBadge>
                                      ) : (
                                        <span data-s-ad6b8b950="" className="status-text--neutral">
                                          {ui.text($.proxyExpiryText(row.proxy))}
                                        </span>
                                      )}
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
                              'cell-last_used_at': AccountLastUsed,
                              'cell-created_at': ({ value }: any) => (
                                <span data-s-ad6b8b950="" className="views-admin-accounts-view__text-25">
                                  {ui.text($.formatDateTime(value))}
                                </span>
                              ),
                              'cell-actions': ({ row }: { row: Account }) => (
                                <div className="flex items-center gap-0.5">
                                  <LiquidButton type="button" variant="ghost" size="icon-sm" className="text-primary"
                                    title={$.t('common.edit')} aria-label={$.t('common.edit')} onClick={() => $.handleEdit(row)}>
                                    <Icon name="edit" size="sm" />
                                  </LiquidButton>
                                  <LiquidButton type="button" variant="ghost" size="icon-sm" className="text-destructive"
                                    title={$.t('admin.accounts.archiveAccount')} aria-label={$.t('admin.accounts.archiveAccount')}
                                    onClick={() => $.handleArchive(row)}>
                                    <Icon name="inbox" size="sm" />
                                  </LiquidButton>
                                  <AccountActionMenu key={row.id} account={row} open={$.openMenuId === row.id}
                                    onOpenChange={open => {
                                      if (open || $.openMenuId === row.id) $.openMenuId = open ? row.id : null
                                    }}
                                    onQueryUsage={$.queryUsage} queryingUsage={$.queryingUsage.has(row.id)}
                                    onAccountUpdated={$.handleAccountUpdated} onReauth={$.handleReAuth}
                                    onRefreshToken={$.handleRefresh} onRecoverState={$.handleRecoverState}
                                    onResetQuota={$.handleResetQuota} onSetPrivacy={$.handleSetPrivacy} />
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
              pagination: () => (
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
              ),
            },
          })}
        />
      }
      {$.renewalAccount && (
        <SubscriptionRenewalDialog
          account={$.renewalAccount}
          onUpdated={$.handleAccountUpdated}
          onConflict={$.reload}
          onClose={() => { $.renewalAccount = null }}
        />
      )}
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
      <SyncFromCrsModal
        show={$.showSync}
        onClose={() => { $.showSync = false }}
        onSynced={$.reload}
      />
      <ImportDataModal
        show={$.showImportData}
        onClose={() => { $.showImportData = false }}
        onImported={$.handleDataImported}
      />
      <BulkEditAccountModal
        show={$.showBulkEdit}
        accountIds={$.bulkEditTarget?.accountIds ?? []}
        upstreamAccountId={$.bulkEditTarget?.upstreamAccountId}
        upstreamAccountType={$.bulkEditTarget?.upstreamAccountType}
        upstreamAccountPlatform={$.bulkEditTarget?.upstreamAccountPlatform}
        selectedPlatforms={$.bulkEditTarget?.selectedPlatforms ?? []}
        selectedTypes={$.bulkEditTarget?.selectedTypes ?? []}
        selectedTiers={$.bulkEditTarget?.selectedTiers ?? []}
        target={$.bulkEditTarget ?? undefined}
        proxies={$.proxies}
        groups={$.groups}
        onClose={() => {
          $.showBulkEdit = false
          $.bulkEditTarget = null
        }}
        onUpdated={$.handleBulkUpdated}
      />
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
            show: $.showArchiveDialog,
            title: $.t('admin.accounts.archiveAccount'),
            message: $.t('admin.accounts.archiveConfirm', {
              name: $.archivingAcc?.name,
            }),
            confirmText: $.t('admin.accounts.archive'),
            cancelText: $.t('common.cancel'),
            danger: false,
            onConfirm: $.confirmArchive,
            onCancel: () => {
              $.showArchiveDialog = false
            },
          })}
        />
      }
      <ConfirmDialog
        show={!!archiveRequest.value}
        title={t('admin.accounts.bulkActions.archive')}
        message={t('admin.accounts.bulkActions.confirmArchive', { count: archiveRequest.value?.length ?? 0 })}
        confirmText={t('admin.accounts.bulkActions.archive')}
        cancelText={t('common.cancel')}
        danger
        onConfirm={handleBulkArchive}
        onCancel={() => { archiveRequest.value = null }}
      />
      <ConfirmDialog
        show={!!exportRequest.value}
        title={exportRequest.value?.format === 'original' ? t('admin.accounts.bulkActions.exportOriginal')
          : t('admin.accounts.bulkActions.exportConfig')}
        message={exportRequest.value?.format === 'original'
          ? t('admin.accounts.bulkActions.confirmOriginal', { count: exportRequest.value.ids.length })
          : t('admin.accounts.bulkActions.confirmConfig', { count: exportRequest.value?.ids.length ?? 0 })}
        confirmText={t('admin.accounts.dataExportConfirm')}
        cancelText={t('common.cancel')}
        onConfirm={$.handleExportData}
        onCancel={() => { exportRequest.value = null }}
      />
      <TotpStepUpDialog className="account-export-step-up" controller={$.accountExportStepUp} />
    </AppLayout>
  )
})
