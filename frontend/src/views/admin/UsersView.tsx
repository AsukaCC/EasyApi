import { LiquidButton } from '@/components/liquid'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { useTableSelection } from '@/composables/useTableSelection'
import { formatDateTime, formatPoints } from '@/utils/format'
import { useRouter } from '@/router/navigation'
import Icon from '@/components/icons/Icon'
import { adminAPI } from '@/api/admin'
import type { AdminUser, AdminGroup, UserAttributeDefinition } from '@/types'
import type { BatchUserUsageStats } from '@/api/admin/dashboard'
import type { PlatformQuotaItem } from '@/api/admin/users'
import type { Column } from '@/components/common/types'
import type { SelectOption } from '@/components/common/Select'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import EmptyState from '@/components/common/EmptyState'
import GroupBadge from '@/components/common/GroupBadge'
import Select from '@/components/common/Select'
import { buildApiKeyGroupFilterOptions } from './apiKeyGroupFilterOptions'
import UserAttributesConfigModal from '@/components/user/UserAttributesConfigModal'
import UserConcurrencyCell from '@/components/user/UserConcurrencyCell'
import PlatformUsageBreakdown from '@/components/user/PlatformUsageBreakdown'
import PlatformCostCell from '@/components/user/PlatformCostCell'
import UserPlatformQuotaCell from '@/components/user/UserPlatformQuotaCell'
import UserCreateModal from '@/components/admin/user/UserCreateModal'
import UserEditModal from '@/components/admin/user/UserEditModal'
import BulkEditUserModal from '@/components/admin/user/BulkEditUserModal'
import ArchivedUsersModal from '@/components/admin/user/ArchivedUsersModal'
import UserPlatformQuotaModal from '@/components/admin/user/UserPlatformQuotaModal'
import UserApiKeysModal from '@/components/admin/user/UserApiKeysModal'
import UserAllowedGroupsModal from '@/components/admin/user/UserAllowedGroupsModal'
import UserBalanceModal from '@/components/admin/user/UserBalanceModal'
import GroupReplaceModal from '@/components/admin/user/GroupReplaceModal'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import {
  useStepUp,
  isStepUpCancelled,
  isStepUpBlocked,
  isStepUpRequired,
  stepUpBlockReason,
} from '@/composables/useStepUp'
import './UsersView.css'

import * as ui from '@/ui/view'

export default ui.view('UsersView', [], [], [], (ctx) => {
  const { t } = useI18n()
  const router = useRouter()

  const appStore = useAppStore()

  // Generate dynamic attribute columns from enabled definitions
  const attributeColumns = computed<Column[]>(() =>
    attributeDefinitions.value
      .filter((def) => def.enabled)
      .map((def) => ({
        key: `attr_${def.id}`,
        label: def.name,
        sortable: false,
      })),
  )

  // Get formatted attribute value for display in table
  const getAttributeValue = (userId: string, attrId: string): string => {
    const userAttrs = userAttributeValues.value[userId]
    if (!userAttrs) return '-'
    const value = userAttrs[attrId]
    if (!value) return '-'

    // Find definition for this attribute
    const def = attributeDefinitions.value.find((d) => d.id === attrId)
    if (!def) return value

    // Format based on type
    if (def.type === 'multi_select' && value) {
      try {
        const arr = JSON.parse(value)
        if (Array.isArray(arr)) {
          // Map values to labels
          return arr
            .map((v) => {
              const opt = def.options?.find((o) => o.value === v)
              return opt?.label || v
            })
            .join(', ')
        }
      } catch {
        return value
      }
    }

    if (def.type === 'select' && value && def.options) {
      const opt = def.options.find((o) => o.value === value)
      return opt?.label || value
    }

    return value
  }

  // All possible columns (for column settings)
  const allColumns = computed<Column[]>(() => [
    { key: 'email', label: t('admin.users.columns.user'), sortable: true },
    { key: 'id', label: t('admin.users.columns.id'), sortable: true },
    { key: 'username', label: t('admin.users.columns.username'), sortable: true },
    { key: 'notes', label: t('admin.users.columns.notes'), sortable: false },
    // Dynamic attribute columns
    ...attributeColumns.value,
    { key: 'role', label: t('admin.users.columns.role'), sortable: true },
    { key: 'groups', label: t('admin.users.columns.groups'), sortable: false },
    { key: 'subscriptions', label: t('admin.users.columns.subscriptions'), sortable: false },
    { key: 'balance', label: t('admin.users.columns.balance'), sortable: true },
    { key: 'balance_platform_quota', label: t('admin.users.columns.balancePlatformQuota'), sortable: false },
    { key: 'usage', label: t('admin.users.columns.usage'), sortable: false },
    { key: 'usage_anthropic', label: t('admin.users.columns.usageAnthropic'), sortable: false },
    { key: 'usage_openai', label: t('admin.users.columns.usageOpenAI'), sortable: false },
    { key: 'concurrency', label: t('admin.users.columns.concurrency'), sortable: true },
    { key: 'status', label: t('admin.users.columns.status'), sortable: true },
    { key: 'last_active_at', label: t('admin.users.columns.lastActive'), sortable: true },
    { key: 'last_used_at', label: t('admin.users.columns.lastUsed'), sortable: true },
    { key: 'created_at', label: t('admin.users.columns.created'), sortable: true },
    { key: 'actions', label: t('admin.users.columns.actions'), sortable: false },
  ])

  // Columns that can be toggled (exclude email and actions which are always visible)
  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => col.key !== 'email' && col.key !== 'actions'),
  )

  // Hidden columns (stored in Set - columns NOT in this set are visible)
  // This way, new columns are visible by default
  const hiddenColumns = reactive<Set<string>>(new Set())

  // Default hidden columns (columns hidden by default on first load)
  const DEFAULT_HIDDEN_COLUMNS = [
    'notes',
    'groups',
    'subscriptions',
    'usage',
    'concurrency',
    'usage_anthropic',
    'usage_openai',
    'balance_platform_quota',
  ]
  const REMOVED_COLUMNS = new Set(['last_login_at'])
  // 强制可见列：加载时会被强制移出 hiddenColumns，并在列设置 UI 上 disabled。
  // 当前没有列需要强制可见 —— last_active_at 已改为可被用户隐藏。
  const FORCED_VISIBLE_COLUMNS = new Set<string>()

  // localStorage keys for column settings
  const HIDDEN_COLUMNS_KEY = 'user-hidden-columns'
  // 列设置 schema 版本号。每次给 DEFAULT_HIDDEN_COLUMNS 新增列时 bump 一次，
  // 并在 VERSION_NEW_HIDDEN_COLUMNS 中登记该版本新增的 key。
  // 这样老用户升级后这些新列会被自动隐藏一次，而不会影响他们对其它老列的偏好。
  const COLUMN_SETTINGS_VERSION_KEY = 'user-column-settings-version'
  const COLUMN_SETTINGS_VERSION = 3
  const VERSION_NEW_HIDDEN_COLUMNS: Record<number, string[]> = {
    2: ['usage_anthropic', 'usage_openai'],
    3: ['balance_platform_quota'],
  }

  // Load saved column settings
  const loadSavedColumns = () => {
    try {
      const saved = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      if (saved) {
        const parsed = JSON.parse(saved) as string[]
        parsed
          .filter((key) => !REMOVED_COLUMNS.has(key) && !FORCED_VISIBLE_COLUMNS.has(key))
          .forEach((key) => hiddenColumns.add(key))

        // 老用户升级：把每个未应用过的版本里新增的默认隐藏列自动追加到 hiddenColumns。
        const storedVersion = Number(localStorage.getItem(COLUMN_SETTINGS_VERSION_KEY) ?? '1')
        if (storedVersion < COLUMN_SETTINGS_VERSION) {
          let mutated = false
          for (let v = storedVersion + 1; v <= COLUMN_SETTINGS_VERSION; v++) {
            for (const key of VERSION_NEW_HIDDEN_COLUMNS[v] ?? []) {
              if (REMOVED_COLUMNS.has(key) || FORCED_VISIBLE_COLUMNS.has(key)) continue
              if (!hiddenColumns.has(key)) {
                hiddenColumns.add(key)
                mutated = true
              }
            }
          }
          if (mutated) saveColumnsToStorage()
          else localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
        }
      } else {
        // Use default hidden columns on first load
        DEFAULT_HIDDEN_COLUMNS.forEach((key) => hiddenColumns.add(key))
        localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
      }
    } catch (e) {
      console.error('Failed to load saved columns:', e)
      DEFAULT_HIDDEN_COLUMNS.forEach((key) => hiddenColumns.add(key))
    }
  }

  // Save column settings to localStorage
  const saveColumnsToStorage = () => {
    try {
      localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify([...hiddenColumns]))
      localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
    } catch (e) {
      console.error('Failed to save columns:', e)
    }
  }

  // Toggle column visibility
  const isForcedVisibleColumn = (key: string) => FORCED_VISIBLE_COLUMNS.has(key)
  const toggleColumn = (key: string) => {
    // 强制可见列(如 last_active_at)在加载时会被恢复成可见，
    // 这里阻止用户在当前会话隐藏它，避免"取消勾选 → 刷新又恢复"的反直觉行为。
    if (FORCED_VISIBLE_COLUMNS.has(key)) return
    const wasHidden = hiddenColumns.has(key)
    if (hiddenColumns.has(key)) {
      hiddenColumns.delete(key)
    } else {
      hiddenColumns.add(key)
    }
    saveColumnsToStorage()
    if (
      wasHidden &&
      (key === 'usage' ||
        key.startsWith('usage_') ||
        key.startsWith('attr_') ||
        key === 'balance_platform_quota')
    ) {
      refreshCurrentPageSecondaryData()
    }
    if (key === 'subscriptions') {
      loadUsers()
    }
    if (wasHidden && key === 'groups') {
      loadAllGroups()
    }
  }

  // Check if column is visible (not in hidden set)
  const isColumnVisible = (key: string) => !hiddenColumns.has(key)
  // usage 主列或任意 usage_<platform> 子列可见时都需要批量拉取用量数据
  // 显式数组保证列头排序按钮的渲染顺序稳定。
  const USAGE_COLUMN_KEYS: readonly string[] = ['usage', 'usage_anthropic', 'usage_openai']
  const PLATFORM_USAGE_COLUMNS = USAGE_COLUMN_KEYS.filter((k) => k !== 'usage')
  const hasVisibleUsageColumn = computed(
    () => !hiddenColumns.has('usage') || PLATFORM_USAGE_COLUMNS.some((k) => !hiddenColumns.has(k)),
  )
  const hasVisibleGroupsColumn = computed(() => !hiddenColumns.has('groups'))
  const hasVisiblePlatformQuotaColumn = computed(() => !hiddenColumns.has('balance_platform_quota'))
  const hasVisibleAttributeColumns = computed(() =>
    attributeDefinitions.value.some((def) => def.enabled && !hiddenColumns.has(`attr_${def.id}`)),
  )

  // Filtered columns based on visibility
  const columns = computed<Column[]>(() =>
    allColumns.value.filter(
      (col) => col.key === 'email' || col.key === 'actions' || !hiddenColumns.has(col.key),
    ),
  )

  const users = ref<AdminUser[]>([])
  const usersTableRef = ref<{
    clearSort?: () => void
    setSort?: (key: string, order: 'asc' | 'desc') => void
  } | null>(null)
  const loading = ref(true)
  const sorting = ref(false)
  const searchQuery = ref('')
  const USER_SORT_STORAGE_KEY = 'admin-users-table-sort'
  const loadInitialSortState = (): { sort_by: string; sort_order: 'asc' | 'desc' } => {
    const fallback = { sort_by: 'created_at', sort_order: 'desc' as 'asc' | 'desc' }
    const sortable = new Set([
      'email',
      'id',
      'username',
      'role',
      'balance',
      'concurrency',
      'status',
      'last_used_at',
      'last_active_at',
      'created_at',
    ])
    try {
      const raw = localStorage.getItem(USER_SORT_STORAGE_KEY)
      if (!raw) return fallback
      const parsed = JSON.parse(raw) as { key?: string; order?: string }
      const key = typeof parsed.key === 'string' ? parsed.key : ''
      if (!sortable.has(key)) return fallback
      return {
        sort_by: key,
        sort_order: parsed.order === 'asc' ? 'asc' : 'desc',
      }
    } catch {
      return fallback
    }
  }
  const sortState = reactive(loadInitialSortState())

  // Groups data for the groups column and the existing "authorised group" filter (active only)
  const allGroups = ref<AdminGroup[]>([])
  const loadAllGroups = async () => {
    if (allGroups.value.length > 0) return
    try {
      allGroups.value = await adminAPI.groups.getAll()
    } catch (e) {
      console.error('Failed to load groups:', e)
    }
  }

  // Groups for the API Key group filter — includes disabled groups so admins can
  // filter users whose keys are still bound to a now-disabled group.
  const allGroupsForApiKeyFilter = ref<AdminGroup[]>([])
  const loadAllGroupsForApiKeyFilter = async () => {
    if (allGroupsForApiKeyFilter.value.length > 0) return
    try {
      allGroupsForApiKeyFilter.value = await adminAPI.groups.getAllIncludingInactive()
    } catch (e) {
      console.error('Failed to load groups for API key filter:', e)
    }
  }
  // Resolve user's accessible groups: exclusive groups first, then public groups
  const getUserGroups = (user: AdminUser) => {
    const exclusive: AdminGroup[] = []
    const publicGroups: AdminGroup[] = []
    for (const g of allGroups.value) {
      if (g.status !== 'active' || g.subscription_type !== 'standard') continue
      if (g.is_exclusive) {
        if (user.allowed_groups?.includes(g.id)) {
          exclusive.push(g)
        }
      } else {
        publicGroups.push(g)
      }
    }
    return { exclusive, publicGroups }
  }

  // Group filter options: "All Groups" + active exclusive groups (value = group name for fuzzy match)
  const groupFilterOptions = computed(() => {
    const options: { value: string; label: string }[] = [
      { value: '', label: t('admin.users.allAuthorizedGroups') },
    ]
    for (const g of allGroups.value) {
      if (g.status !== 'active' || !g.is_exclusive || g.subscription_type !== 'standard') continue
      options.push({ value: g.name, label: g.name })
    }
    return options
  })

  // API Key group filter options: "All" + groups partitioned by type (value = group id).
  // Uses allGroupsForApiKeyFilter which includes disabled groups.
  const apiKeyGroupFilterOptions = computed(
    () =>
      buildApiKeyGroupFilterOptions(allGroupsForApiKeyFilter.value, {
        all: t('admin.users.allApiKeyGroups'),
        exclusive: t('admin.users.apiKeyGroupExclusive'),
        public: t('admin.users.apiKeyGroupPublic'),
        subscription: t('admin.users.apiKeyGroupSubscription'),
        disabled: t('admin.users.apiKeyGroupDisabled'),
      }) as SelectOption[],
  )

  // Filter values (role, status, and custom attributes)
  const filters = reactive({
    role: '',
    status: '',
    group: '', // group name for fuzzy match, '' = all
    apiKeyGroup: null as string | null, // group id bound to the user's API keys, null = all
  })
  const activeAttributeFilters = reactive<Record<string, string>>({})

  // Visible filters tracking (which filters are shown in the UI)
  // Keys: 'role', 'status', 'attr_${id}'
  const visibleFilters = reactive<Set<string>>(new Set())

  // Dropdown states
  const showFilterDropdown = ref(false)
  const showColumnDropdown = ref(false)

  // Dropdown refs for click outside detection
  const filterDropdownRef = ref<HTMLElement | null>(null)
  const columnDropdownRef = ref<HTMLElement | null>(null)

  // localStorage keys
  const FILTER_VALUES_KEY = 'user-filter-values'
  const VISIBLE_FILTERS_KEY = 'user-visible-filters'

  // All filterable attribute definitions (enabled attributes)
  const filterableAttributes = computed(() => attributeDefinitions.value.filter((def) => def.enabled))

  // Built-in filter definitions
  const builtInFilters = computed(() => [
    { key: 'role', name: t('admin.users.columns.role'), type: 'select' as const },
    { key: 'status', name: t('admin.users.columns.status'), type: 'select' as const },
    { key: 'group', name: t('admin.users.authorizedGroupFilter'), type: 'select' as const },
    { key: 'apiKeyGroup', name: t('admin.users.apiKeyGroupFilter'), type: 'select' as const },
  ])

  // Load saved filters from localStorage
  const loadSavedFilters = () => {
    try {
      // Load visible filters
      const savedVisible = localStorage.getItem(VISIBLE_FILTERS_KEY)
      if (savedVisible) {
        const parsed = JSON.parse(savedVisible) as string[]
        parsed.forEach((key) => visibleFilters.add(key))
      }
      // Load filter values
      const savedValues = localStorage.getItem(FILTER_VALUES_KEY)
      if (savedValues) {
        const parsed = JSON.parse(savedValues)
        if (parsed.role) filters.role = parsed.role
        if (parsed.status) filters.status = parsed.status
        if (parsed.group) filters.group = parsed.group
        if (typeof parsed.apiKeyGroup === 'string') filters.apiKeyGroup = parsed.apiKeyGroup
        if (parsed.attributes) {
          Object.assign(activeAttributeFilters, parsed.attributes)
        }
      }
    } catch (e) {
      console.error('Failed to load saved filters:', e)
    }
  }

  // Save filters to localStorage
  const saveFiltersToStorage = () => {
    try {
      // Save visible filters
      localStorage.setItem(VISIBLE_FILTERS_KEY, JSON.stringify([...visibleFilters]))
      // Save filter values
      const values = {
        role: filters.role,
        status: filters.status,
        group: filters.group,
        apiKeyGroup: filters.apiKeyGroup,
        attributes: activeAttributeFilters,
      }
      localStorage.setItem(FILTER_VALUES_KEY, JSON.stringify(values))
    } catch (e) {
      console.error('Failed to save filters:', e)
    }
  }

  // Get attribute definition by ID
  const getAttributeDefinition = (attrId: string): UserAttributeDefinition | undefined => {
    return attributeDefinitions.value.find((d) => d.id === attrId)
  }
  const usageStats = ref<Record<string, BatchUserUsageStats>>({})
  const platformQuotaStats = ref<Record<string, PlatformQuotaItem[]>>({})

  const getPlatformUsage = (userId: string, platform: string) =>
    usageStats.value[userId]?.by_platform?.find((p) => p.platform === platform)

  // 用量列使用自定义菜单选择统计口径，但排序本身交给用户列表接口完成，
  // 这样筛选结果会先全局排序再分页，不会出现每一页各自排序的问题。
  type UsageMetric = 'today' | 'total'
  type UsageSortState = { key: string; metric: UsageMetric; order: 'asc' | 'desc' } | null
  const USAGE_SORT_STORAGE_KEY = 'admin-users-usage-sort'
  // 列头排序按钮点击后弹出的"今日/近30天"选择菜单，同时只允许一个列展开。
  const openUsageSortMenu = ref<string | null>(null)

  const loadInitialUsageSort = (): UsageSortState => {
    try {
      const raw = localStorage.getItem(USAGE_SORT_STORAGE_KEY)
      if (!raw) return null
      const parsed = JSON.parse(raw) as Partial<{ key: string; metric: string; order: string }>
      if (!parsed.key || !USAGE_COLUMN_KEYS.includes(parsed.key)) return null
      const metric: UsageMetric = parsed.metric === 'total' ? 'total' : 'today'
      const order: 'asc' | 'desc' = parsed.order === 'asc' ? 'asc' : 'desc'
      return { key: parsed.key, metric, order }
    } catch {
      return null
    }
  }
  const usageSort = ref<UsageSortState>(loadInitialUsageSort())
  const usageServerSortKey = (key: string, metric: UsageMetric) => `${key}_${metric}`

  if (usageSort.value) {
    sortState.sort_by = usageServerSortKey(usageSort.value.key, usageSort.value.metric)
    sortState.sort_order = usageSort.value.order
  }
  const persistUsageSort = () => {
    try {
      if (usageSort.value) {
        localStorage.setItem(USAGE_SORT_STORAGE_KEY, JSON.stringify(usageSort.value))
      } else {
        localStorage.removeItem(USAGE_SORT_STORAGE_KEY)
      }
    } catch (e) {
      console.error('Failed to persist usage sort:', e)
    }
  }
  const clearUsageSort = () => {
    if (!usageSort.value) return
    usageSort.value = null
    openUsageSortMenu.value = null
    persistUsageSort()
  }

  const isUsageSortActive = (key: string, metric: UsageMetric) =>
    !!usageSort.value && usageSort.value.key === key && usageSort.value.metric === metric
  const getUsageSortOrder = (key: string, metric: UsageMetric): 'asc' | 'desc' | null =>
    isUsageSortActive(key, metric) ? usageSort.value!.order : null

  // 三态循环：desc → asc → off。选完即关闭菜单（用户大多希望"选中即应用"，
  // 想再切换 order 时重新打开菜单点同一项即可）。
  const toggleUsageSort = (key: string, metric: UsageMetric) => {
    const cur = usageSort.value
    if (cur && cur.key === key && cur.metric === metric) {
      usageSort.value = cur.order === 'desc' ? { key, metric, order: 'asc' } : null
    } else {
      usageSort.value = { key, metric, order: 'desc' }
    }
    if (usageSort.value) {
      sortState.sort_by = usageServerSortKey(key, metric)
      sortState.sort_order = usageSort.value.order
      usersTableRef.value?.clearSort?.()
    } else {
      sortState.sort_by = 'created_at'
      sortState.sort_order = 'desc'
      usersTableRef.value?.setSort?.('created_at', 'desc')
    }
    persistUsageSort()
    openUsageSortMenu.value = null
    pagination.page = 1
    void fetchUsers(true)
  }

  // 点击图标本身不触发排序，仅开关菜单；首次排序由用户在菜单内选择 metric 触发（默认 desc，详见 toggleUsageSort）。
  const toggleUsageSortMenu = (key: string) => {
    openUsageSortMenu.value = openUsageSortMenu.value === key ? null : key
  }

  const {
    selectedIds,
    selectedCount,
    setSelectedIds,
    clear: clearSelection,
    removeMany: removeSelectedIds,
  } = useTableSelection<AdminUser>({
    rows: users,
    getId: (user) => user.id,
  })

  const handleSelectedKeysUpdate = (keys: Array<string | number>) => {
    setSelectedIds(keys.filter((key): key is string => typeof key === 'string'))
  }

  const getUserSelectionLabel = (user: AdminUser) =>
    t('admin.users.bulkLimits.selectUser', { email: user.email })

  // User attribute definitions and values
  const attributeDefinitions = ref<UserAttributeDefinition[]>([])
  const userAttributeValues = ref<Record<string, Record<string, string>>>({})
  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
    pages: 0,
  })

  const showCreateModal = ref(false)
  const showEditModal = ref(false)
  const showBulkEditModal = ref(false)
  const showArchivedUsersModal = ref(false)
  const showDeleteDialog = ref(false)
  const bulkDeleteIds = ref<string[]>([])
  const bulkDeleting = ref(false)
  const showApiKeysModal = ref(false)
  const showAttributesModal = ref(false)
  const showPlatformQuotaModal = ref(false)
  const editingUser = ref<AdminUser | null>(null)
  const deletingUser = ref<AdminUser | null>(null)
  const viewingUser = ref<AdminUser | null>(null)
  const platformQuotaUser = ref<AdminUser | null>(null)

  const handlePlatformQuota = (user: AdminUser) => {
    platformQuotaUser.value = user
    showPlatformQuotaModal.value = true
  }

  const closePlatformQuotaModal = () => {
    showPlatformQuotaModal.value = false
    platformQuotaUser.value = null
  }
  let abortController: AbortController | null = null
  let secondaryDataSeq = 0

  const loadUsersSecondaryData = async (userIds: string[], signal?: AbortSignal, expectedSeq?: number) => {
    if (userIds.length === 0) return

    const tasks: Promise<void>[] = []

    if (hasVisibleUsageColumn.value) {
      tasks.push(
        (async () => {
          try {
            const usageResponse = await adminAPI.dashboard.getBatchUsersUsage(userIds)
            if (signal?.aborted) return
            if (typeof expectedSeq === 'number' && expectedSeq !== secondaryDataSeq) return
            usageStats.value = usageResponse.stats
          } catch (e) {
            if (signal?.aborted) return
            console.error('Failed to load usage stats:', e)
          }
        })(),
      )
    }

    if (attributeDefinitions.value.length > 0 && hasVisibleAttributeColumns.value) {
      tasks.push(
        (async () => {
          try {
            const attrResponse = await adminAPI.userAttributes.getBatchUserAttributes(userIds)
            if (signal?.aborted) return
            if (typeof expectedSeq === 'number' && expectedSeq !== secondaryDataSeq) return
            userAttributeValues.value = attrResponse.attributes
          } catch (e) {
            if (signal?.aborted) return
            console.error('Failed to load user attribute values:', e)
          }
        })(),
      )
    }

    if (hasVisiblePlatformQuotaColumn.value) {
      tasks.push(
        (async () => {
          try {
            // 无批量端点：对当前页用户逐个拉取，分块并发（每批 6），批间检查中止条件，避免大 pageSize 时请求洪峰
            const CHUNK = 6
            for (let i = 0; i < userIds.length; i += CHUNK) {
              if (signal?.aborted) return
              if (typeof expectedSeq === 'number' && expectedSeq !== secondaryDataSeq) return
              const chunk = userIds.slice(i, i + CHUNK)
              const results = await Promise.allSettled(
                chunk.map((id) => adminAPI.users.getPlatformQuotas(id)),
              )
              if (signal?.aborted) return
              if (typeof expectedSeq === 'number' && expectedSeq !== secondaryDataSeq) return
              const merged = { ...platformQuotaStats.value }
              results.forEach((r, idx) => {
                if (r.status === 'fulfilled') {
                  merged[chunk[idx]] = r.value.platform_quotas || []
                }
              })
              platformQuotaStats.value = merged
            }
          } catch (e) {
            if (signal?.aborted) return
            console.error('Failed to load platform quotas:', e)
          }
        })(),
      )
    }

    if (tasks.length > 0) {
      await Promise.allSettled(tasks)
    }
  }

  const refreshCurrentPageSecondaryData = () => {
    const userIds = users.value.map((u) => u.id)
    if (userIds.length === 0) return
    const seq = ++secondaryDataSeq
    void loadUsersSecondaryData(userIds, undefined, seq)
  }

  // Action Menu State
  const activeMenuId = ref<string | null>(null)
  const menuPosition = ref<{ top: number; left: number } | null>(null)

  const openActionMenu = (user: AdminUser, e: MouseEvent) => {
    if (activeMenuId.value === user.id) {
      closeActionMenu()
    } else {
      const target = e.currentTarget as HTMLElement
      if (!target) {
        closeActionMenu()
        return
      }

      const rect = target.getBoundingClientRect()
      const menuWidth = 200
      const menuHeight = 240
      const padding = 8
      const viewportWidth = window.innerWidth
      const viewportHeight = window.innerHeight

      let left, top

      if (viewportWidth < 768) {
        // 居中显示,水平位置
        left = Math.max(
          padding,
          Math.min(rect.left + rect.width / 2 - menuWidth / 2, viewportWidth - menuWidth - padding),
        )

        // 优先显示在按钮下方
        top = rect.bottom + 4

        // 如果下方空间不够,显示在上方
        if (top + menuHeight > viewportHeight - padding) {
          top = rect.top - menuHeight - 4
          // 如果上方也不够,就贴在视口顶部
          if (top < padding) {
            top = padding
          }
        }
      } else {
        left = Math.max(padding, Math.min(e.clientX - menuWidth, viewportWidth - menuWidth - padding))
        top = e.clientY
        if (top + menuHeight > viewportHeight - padding) {
          top = viewportHeight - menuHeight - padding
        }
      }

      menuPosition.value = { top, left }
      activeMenuId.value = user.id
    }
  }

  const closeActionMenu = () => {
    activeMenuId.value = null
    menuPosition.value = null
  }

  // Close menu when clicking outside
  const handleClickOutside = (event: MouseEvent) => {
    const target = event.target as HTMLElement
    if (!target.closest('.action-menu-trigger') && !target.closest('.action-menu-content')) {
      closeActionMenu()
    }
    // Close filter dropdown when clicking outside
    if (filterDropdownRef.value && !filterDropdownRef.value.contains(target)) {
      showFilterDropdown.value = false
    }
    // Close column dropdown when clicking outside
    if (columnDropdownRef.value && !columnDropdownRef.value.contains(target)) {
      showColumnDropdown.value = false
    }
    // Close usage sort dropdown when clicking outside any usage-sort-trigger
    if (openUsageSortMenu.value !== null && !target.closest('.usage-sort-trigger')) {
      openUsageSortMenu.value = null
    }
    // Close expanded group dropdown when clicking outside
    if (expandedGroupUserId.value !== null) {
      expandedGroupUserId.value = null
    }
  }

  // Allowed groups modal state
  const showAllowedGroupsModal = ref(false)
  const allowedGroupsUser = ref<AdminUser | null>(null)

  // Expanded group dropdown state (click to show exclusive groups list)
  const expandedGroupUserId = ref<string | null>(null)
  const toggleExpandedGroup = (userId: string) => {
    expandedGroupUserId.value = expandedGroupUserId.value === userId ? null : userId
  }

  // Group replace modal state
  const showGroupReplaceModal = ref(false)
  const groupReplaceUser = ref<AdminUser | null>(null)
  const groupReplaceOldGroup = ref<{ id: string; name: string } | null>(null)

  // Balance (Deposit/Withdraw) modal state
  const showBalanceModal = ref(false)
  const balanceUser = ref<AdminUser | null>(null)
  const balanceOperation = ref<'add' | 'subtract'>('add')

  // 计算剩余天数
  const getDaysRemaining = (expiresAt: string): number => {
    const now = new Date()
    const expires = new Date(expiresAt)
    const diffMs = expires.getTime() - now.getTime()
    return Math.ceil(diffMs / (1000 * 60 * 60 * 24))
  }

  const loadAttributeDefinitions = async () => {
    try {
      attributeDefinitions.value = await adminAPI.userAttributes.listEnabledDefinitions()
    } catch (e) {
      console.error('Failed to load attribute definitions:', e)
    }
  }

  // Handle attributes modal close - reload definitions and users
  const handleAttributesModalClose = async () => {
    showAttributesModal.value = false
    await loadAttributeDefinitions()
    loadUsers()
  }

  const loadUsers = () => fetchUsers(false)
  const fetchUsers = async (forSort: boolean) => {
    sorting.value = forSort
    abortController?.abort()
    const currentAbortController = new AbortController()
    abortController = currentAbortController
    const { signal } = currentAbortController
    loading.value = true
    try {
      // Build attribute filters from active filters
      const attrFilters: Record<string, string> = {}
      for (const [attrId, value] of Object.entries(activeAttributeFilters)) {
        if (value) {
          attrFilters[attrId] = value
        }
      }

      const response = await adminAPI.users.list(
        pagination.page,
        pagination.page_size,
        {
          role: filters.role as any,
          status: filters.status as any,
          search: searchQuery.value || undefined,
          group_name: filters.group || undefined,
          api_key_group_id: filters.apiKeyGroup ?? undefined,
          attributes: Object.keys(attrFilters).length > 0 ? attrFilters : undefined,
          // 始终请求 subscriptions：列隐藏时仍需用于 UserPlatformQuotaModal 的 active-subscription 警示 banner
          include_subscriptions: true,
          sort_by: sortState.sort_by,
          sort_order: sortState.sort_order,
        },
        { signal },
      )
      if (signal.aborted) {
        return
      }
      users.value = response.items
      pagination.total = response.total
      pagination.pages = response.pages
      const userIds = response.items.map((u) => u.id)
      const visibleIds = new Set(userIds)
      function retainSortedValues<T>(values: Record<string, T>): Record<string, T> {
        if (!forSort) return {}
        return Object.fromEntries(Object.entries(values).filter(([id]) => visibleIds.has(id)))
      }
      usageStats.value = retainSortedValues(usageStats.value)
      userAttributeValues.value = retainSortedValues(userAttributeValues.value)
      platformQuotaStats.value = retainSortedValues(platformQuotaStats.value)
      // Defer heavy secondary data so table can render first.
      if (response.items.length > 0) {
        const seq = ++secondaryDataSeq
        window.setTimeout(() => {
          if (signal.aborted || seq !== secondaryDataSeq) return
          void loadUsersSecondaryData(userIds, signal, seq)
        }, 50)
      }
    } catch (error: any) {
      const errorInfo = error as { name?: string; code?: string }
      if (
        errorInfo?.name === 'AbortError' ||
        errorInfo?.name === 'CanceledError' ||
        errorInfo?.code === 'ERR_CANCELED'
      ) {
        return
      }
      const message = error.response?.data?.detail || error.message || t('admin.users.failedToLoad')
      appStore.showError(message)
      console.error('Error loading users:', error)
    } finally {
      if (abortController === currentAbortController) {
        loading.value = false
        sorting.value = false
      }
    }
  }

  const handleBulkLimitsSuccess = async () => {
    clearSelection()
    await loadUsers()
  }

  let searchTimeout: ReturnType<typeof setTimeout>
  const handleSearch = () => {
    clearTimeout(searchTimeout)
    searchTimeout = setTimeout(() => {
      pagination.page = 1
      loadUsers()
    }, 300)
  }

  const handlePageChange = (page: number) => {
    // 确保页码在有效范围内
    const validPage = Math.max(1, Math.min(page, pagination.pages || 1))
    pagination.page = validPage
    loadUsers()
  }

  const handlePageSizeChange = (pageSize: number) => {
    pagination.page_size = pageSize
    pagination.page = 1
    loadUsers()
  }

  const handleSort = (key: string, order: 'asc' | 'desc') => {
    clearUsageSort()
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    void fetchUsers(true)
  }

  // Filter helpers
  const getAttributeDefinitionName = (attrId: string): string => {
    const def = attributeDefinitions.value.find((d) => d.id === attrId)
    return def?.name || String(attrId)
  }

  // Toggle a built-in filter (role/status)
  const toggleBuiltInFilter = (key: string) => {
    if (visibleFilters.has(key)) {
      visibleFilters.delete(key)
      if (key === 'role') filters.role = ''
      if (key === 'status') filters.status = ''
      if (key === 'group') filters.group = ''
      if (key === 'apiKeyGroup') filters.apiKeyGroup = null
    } else {
      visibleFilters.add(key)
      if (key === 'group') loadAllGroups()
      if (key === 'apiKeyGroup') loadAllGroupsForApiKeyFilter()
    }
    saveFiltersToStorage()
    pagination.page = 1
    loadUsers()
  }

  // Toggle a custom attribute filter
  const toggleAttributeFilter = (attr: UserAttributeDefinition) => {
    const key = `attr_${attr.id}`
    if (visibleFilters.has(key)) {
      visibleFilters.delete(key)
      delete activeAttributeFilters[attr.id]
    } else {
      visibleFilters.add(key)
      activeAttributeFilters[attr.id] = ''
    }
    saveFiltersToStorage()
    pagination.page = 1
    loadUsers()
  }

  const updateAttributeFilter = (attrId: string, value: string) => {
    activeAttributeFilters[attrId] = value
  }

  // Apply filter and save to localStorage
  const applyFilter = () => {
    saveFiltersToStorage()
    loadUsers()
  }

  const handleEdit = (user: AdminUser) => {
    editingUser.value = user
    showEditModal.value = true
  }

  const closeEditModal = () => {
    showEditModal.value = false
    editingUser.value = null
  }

  const handleToggleStatus = async (user: AdminUser) => {
    const newStatus = user.status === 'active' ? 'disabled' : 'active'
    try {
      const updated = await adminAPI.users.toggleStatus(user.id, newStatus)
      appStore.showSuccess(
        newStatus === 'active' ? t('admin.users.userEnabled') : t('admin.users.userDisabled'),
      )
      if (loading.value) {
        // 与本次更新并发的列表请求可能读到更新前的状态，重新拉取保证一致。
        loadUsers()
        return
      }
      // 更新接口的响应不含 current_concurrency、subscriptions 等列表专属字段，只回写状态相关字段。
      const row = users.value.find((u) => u.id === user.id)
      if (row) {
        row.status = updated.status
        row.updated_at = updated.updated_at
      }
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.users.failedToToggle'))
      console.error('Error toggling user status:', error)
    }
  }

  const handleViewApiKeys = (user: AdminUser) => {
    viewingUser.value = user
    showApiKeysModal.value = true
  }

  const closeApiKeysModal = () => {
    showApiKeysModal.value = false
    viewingUser.value = null
  }

  const handleAllowedGroups = (user: AdminUser) => {
    allowedGroupsUser.value = user
    showAllowedGroupsModal.value = true
  }

  const closeAllowedGroupsModal = () => {
    showAllowedGroupsModal.value = false
    allowedGroupsUser.value = null
  }

  const openGroupReplace = (user: AdminUser, group: { id: string; name: string }) => {
    expandedGroupUserId.value = null
    groupReplaceUser.value = user
    groupReplaceOldGroup.value = group
    showGroupReplaceModal.value = true
  }

  const closeGroupReplaceModal = () => {
    showGroupReplaceModal.value = false
    groupReplaceUser.value = null
    groupReplaceOldGroup.value = null
  }

  const handleDelete = (user: AdminUser) => {
    deletingUser.value = user
    showDeleteDialog.value = true
  }

  const deleteStepUp = useStepUp()
  const confirmDelete = async () => {
    if (!deletingUser.value) return
    const deletedUserId = deletingUser.value.id
    showDeleteDialog.value = false
    deletingUser.value = null
    try {
      await deleteStepUp.run(() => adminAPI.users.delete(deletedUserId))
      removeSelectedIds([deletedUserId])
      appStore.showSuccess(t('admin.users.userDeleted'))
      loadUsers()
    } catch (error: any) {
      if (isStepUpCancelled(error)) return
      if (isStepUpBlocked(error)) {
        appStore.showError(
          t(
            stepUpBlockReason(error) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
              ? 'stepUp.adminApiKeyForbidden'
              : 'stepUp.notEnabled',
          ),
        )
        return
      }
      appStore.showError(error.response?.data?.detail || t('admin.users.failedToDelete'))
      console.error('Error deleting user:', error)
    }
  }

  const openBulkDeleteDialog = () => {
    if (bulkDeleting.value || selectedIds.value.length === 0) return
    bulkDeleteIds.value = [...selectedIds.value]
  }

  const confirmBulkDelete = async () => {
    if (bulkDeleting.value || bulkDeleteIds.value.length === 0) return

    const ids = [...bulkDeleteIds.value]
    bulkDeleteIds.value = []
    bulkDeleting.value = true
    try {
      const result = await adminAPI.users.bulkDelete(ids)
      const gated = result.failures.filter(({ error }) => isStepUpRequired(error))
      if (gated.length > 0) {
        result.failures = result.failures.filter(({ error }) => !isStepUpRequired(error))
        if (await deleteStepUp.prompt()) {
          const retry = await adminAPI.users.bulkDelete(gated.map(({ id }) => id))
          result.succeededIds.push(...retry.succeededIds)
          result.failures.push(...retry.failures)
        }
      }
      removeSelectedIds(result.succeededIds)

      if (result.succeededIds.length > 0) {
        appStore.showSuccess(
          t('admin.users.bulkDelete.success', {
            count: result.succeededIds.length,
          }),
        )
        pagination.page = 1
      }
      if (result.failures.length > 0) {
        appStore.showError(
          t('admin.users.bulkDelete.failed', {
            count: result.failures.length,
          }),
        )
      }
      await loadUsers()
    } catch (error: any) {
      appStore.showError(
        error.response?.data?.detail ||
          error.message ||
          t('admin.users.bulkDelete.failed', {
            count: ids.length,
          }),
      )
      console.error('Error deleting selected users:', error)
    } finally {
      bulkDeleting.value = false
    }
  }

  const handleArchivedUserRestored = () => {
    appStore.showSuccess(t('admin.users.archive.restoredSuccess'))
    void loadUsers()
  }

  const handleDeposit = (user: AdminUser) => {
    balanceUser.value = user
    balanceOperation.value = 'add'
    showBalanceModal.value = true
  }

  const handleWithdraw = (user: AdminUser) => {
    balanceUser.value = user
    balanceOperation.value = 'subtract'
    showBalanceModal.value = true
  }

  const closeBalanceModal = () => {
    showBalanceModal.value = false
    balanceUser.value = null
  }

  const handleBalanceHistory = (user: AdminUser) => {
    void router.push({ path: '/admin/users/point-changes', query: { user_id: user.id } })
  }

  // 滚动时关闭菜单
  const handleScroll = () => {
    closeActionMenu()
  }

  onMounted(async () => {
    if (usageSort.value) {
      usersTableRef.value?.clearSort?.()
    }
    await loadAttributeDefinitions()
    loadSavedFilters()
    loadSavedColumns()
    loadUsers()
    if (hasVisibleGroupsColumn.value || visibleFilters.has('group')) {
      loadAllGroups()
    }
    if (visibleFilters.has('apiKeyGroup')) {
      loadAllGroupsForApiKeyFilter()
    }
    document.addEventListener('click', handleClickOutside)
    window.addEventListener('scroll', handleScroll, true)
  })

  onUnmounted(() => {
    document.removeEventListener('click', handleClickOutside)
    window.removeEventListener('scroll', handleScroll, true)
    clearTimeout(searchTimeout)
    abortController?.abort()
  })

  const $ = ui.bindings({
    loadUsers,
    loading,
    t,
    showFilterDropdown,
    builtInFilters,
    toggleBuiltInFilter,
    visibleFilters,
    filterableAttributes,
    toggleAttributeFilter,
    showColumnDropdown,
    toggleableColumns,
    isForcedVisibleColumn,
    toggleColumn,
    isColumnVisible,
    showAttributesModal,
    showArchivedUsersModal,
    showCreateModal,
    handleSearch,
    searchQuery,
    applyFilter,
    filters,
    groupFilterOptions,
    apiKeyGroupFilterOptions,
    activeAttributeFilters,
    updateAttributeFilter,
    getAttributeDefinitionName,
    getAttributeDefinition,
    showBulkEditModal,
    selectedCount,
    bulkDeleting,
    openBulkDeleteDialog,
    columns,
    users,
    sorting,
    selectedIds,
    getUserSelectionLabel,
    USER_SORT_STORAGE_KEY,
    handleSort,
    handleSelectedKeysUpdate,
    getAttributeValue,
    attributeDefinitions,
    toggleExpandedGroup,
    getUserGroups,
    expandedGroupUserId,
    openGroupReplace,
    allGroups,
    getDaysRemaining,
    formatDateTime,
    handleBalanceHistory,
    formatPoints,
    handleDeposit,
    handlePlatformQuota,
    platformQuotaStats,
    usageSort,
    toggleUsageSortMenu,
    isUsageSortActive,
    toggleUsageSort,
    getUsageSortOrder,
    openUsageSortMenu,
    USAGE_COLUMN_KEYS,
    usageStats,
    getPlatformUsage,
    handleEdit,
    handleToggleStatus,
    openActionMenu,
    activeMenuId,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    menuPosition,
    handleViewApiKeys,
    closeActionMenu,
    handleAllowedGroups,
    handleWithdraw,
    handleDelete,
    showDeleteDialog,
    deletingUser,
    confirmDelete,
    deleteStepUp,
    bulkDeleteIds,
    confirmBulkDelete,
    showEditModal,
    editingUser,
    closeEditModal,
    handleBulkLimitsSuccess,
    handleArchivedUserRestored,
    showPlatformQuotaModal,
    platformQuotaUser,
    closePlatformQuotaModal,
    showApiKeysModal,
    viewingUser,
    closeApiKeysModal,
    showAllowedGroupsModal,
    allowedGroupsUser,
    closeAllowedGroupsModal,
    showBalanceModal,
    balanceUser,
    balanceOperation,
    closeBalanceModal,
    showGroupReplaceModal,
    groupReplaceUser,
    groupReplaceOldGroup,
    closeGroupReplaceModal,
    handleAttributesModalClose,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-81a0a36aa': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-81a0a36aa': '',
                    variant: 'outline',
                    onClick: $.loadUsers,
                    disabled: $.loading,
                    className: 'views-admin-users-view__action btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-81a0a36aa': '',
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-admin-users-view__icon-14' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <div
                  {...ui.dom({
                    'data-s-81a0a36aa': '',
                    className: 'views-admin-users-view__panel-9 filter-toolbar',
                    ref: ctx.attach('filterDropdownRef', filterDropdownRef),
                  })}
                >
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-81a0a36aa': '',
                        variant: 'outline',
                        onClick: () => {
                          $.showFilterDropdown = !$.showFilterDropdown
                        },
                        className: 'views-admin-users-view__action btn btn-secondary',
                        title: $.t('admin.users.filterSettings'),
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            name: 'filter',
                            size: 'sm',
                            className: 'views-admin-users-view__icon-2',
                          })}
                        />
                      }
                      {
                        <span data-s-81a0a36aa="" className="views-admin-users-view__text">
                          {ui.text($.t('admin.users.filterSettings'))}
                        </span>
                      }
                    </LiquidButton>
                  }
                  {$.showFilterDropdown ? (
                    <div
                      data-s-81a0a36aa=""
                      className="views-admin-users-view__panel-10 dropdown dropdown--menu"
                    >
                      {ui.list($.builtInFilters, (filter) => (
                        <LiquidButton
                          key={filter.key}
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            variant: 'ghost',
                            onClick: () => {
                              $.toggleBuiltInFilter(filter.key)
                            },
                            className: 'views-admin-users-view__action-2 dropdown-item',
                          })}
                        >
                          {<span data-s-81a0a36aa="">{ui.text(filter.name)}</span>}
                          {$.visibleFilters.has(filter.key) ? (
                            <Icon
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                name: 'check',
                                size: 'sm',
                                className: 'views-admin-users-view__icon-3',
                                strokeWidth: 2,
                              })}
                            />
                          ) : null}
                        </LiquidButton>
                      ))}
                      {$.filterableAttributes.length > 0 ? (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-11" />
                      ) : null}
                      {ui.list($.filterableAttributes, (attr) => (
                        <LiquidButton
                          key={attr.id}
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            variant: 'ghost',
                            onClick: () => {
                              $.toggleAttributeFilter(attr)
                            },
                            className: 'views-admin-users-view__action-2 dropdown-item',
                          })}
                        >
                          {<span data-s-81a0a36aa="">{ui.text(attr.name)}</span>}
                          {$.visibleFilters.has(`attr_${attr.id}`) ? (
                            <Icon
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                name: 'check',
                                size: 'sm',
                                className: 'views-admin-users-view__icon-3',
                                strokeWidth: 2,
                              })}
                            />
                          ) : null}
                        </LiquidButton>
                      ))}
                    </div>
                  ) : null}
                </div>
              }
              {
                <div
                  {...ui.dom({
                    'data-s-81a0a36aa': '',
                    className: 'views-admin-users-view__panel-9 filter-toolbar',
                    ref: ctx.attach('columnDropdownRef', columnDropdownRef),
                  })}
                >
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-81a0a36aa': '',
                        variant: 'outline',
                        onClick: () => {
                          $.showColumnDropdown = !$.showColumnDropdown
                        },
                        className: 'views-admin-users-view__action btn btn-secondary',
                        title: $.t('admin.users.columnSettings'),
                      })}
                    >
                      {
                        <svg
                          {...ui.dom({
                            'data-s-81a0a36aa': '',
                            className: 'views-admin-users-view__icon-4',
                            fill: 'none',
                            stroke: 'currentColor',
                            viewBox: '0 0 24 24',
                            strokeWidth: '1.5',
                          })}
                        >
                          {
                            <path
                              data-s-81a0a36aa=""
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              d="M9 4.5v15m6-15v15m-10.875 0h15.75c.621 0 1.125-.504 1.125-1.125V5.625c0-.621-.504-1.125-1.125-1.125H4.125C3.504 4.5 3 5.004 3 5.625v12.75c0 .621.504 1.125 1.125 1.125z"
                            />
                          }
                        </svg>
                      }
                      {
                        <span data-s-81a0a36aa="" className="views-admin-users-view__text">
                          {ui.text($.t('admin.users.columnSettings'))}
                        </span>
                      }
                    </LiquidButton>
                  }
                  {$.showColumnDropdown ? (
                    <div
                      data-s-81a0a36aa=""
                      className="views-admin-users-view__panel-12 dropdown dropdown--menu"
                    >
                      {ui.list($.toggleableColumns, (col) => (
                        <LiquidButton
                          key={col.key}
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            variant: 'ghost',
                            disabled: $.isForcedVisibleColumn(col.key),
                            onClick: () => {
                              $.toggleColumn(col.key)
                            },
                            className: [
                              'views-admin-users-view__action-13 dropdown-item',
                              $.isForcedVisibleColumn(col.key)
                                ? 'views-admin-users-view__action-14'
                                : 'views-admin-users-view__action-15',
                            ],
                            title: $.isForcedVisibleColumn(col.key)
                              ? $.t('admin.users.columnAlwaysVisible')
                              : '',
                          })}
                        >
                          {<span data-s-81a0a36aa="">{ui.text(col.label)}</span>}
                          {$.isColumnVisible(col.key) ? (
                            <Icon
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                name: 'check',
                                size: 'sm',
                                className: $.isForcedVisibleColumn(col.key)
                                  ? 'views-admin-users-view__icon-15'
                                  : 'views-admin-users-view__icon-3',
                                strokeWidth: 2,
                              })}
                            />
                          ) : null}
                        </LiquidButton>
                      ))}
                    </div>
                  ) : null}
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-81a0a36aa': '',
                    variant: 'outline',
                    onClick: () => {
                      $.showAttributesModal = true
                    },
                    className: 'views-admin-users-view__action btn btn-secondary',
                    title: $.t('admin.users.attributes.configButton'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-81a0a36aa': '',
                        name: 'cog',
                        size: 'sm',
                        className: 'views-admin-users-view__icon-2',
                      })}
                    />
                  }
                  {
                    <span data-s-81a0a36aa="" className="views-admin-users-view__text">
                      {ui.text($.t('admin.users.attributes.configButton'))}
                    </span>
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-81a0a36aa': '',
                    variant: 'outline',
                    className: 'btn btn-secondary',
                    'data-test': 'open-archived-users',
                    onClick: () => {
                      $.showArchivedUsersModal = true
                    },
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-81a0a36aa': '',
                        name: 'inbox',
                        size: 'md',
                        className: 'views-admin-users-view__icon-5',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.users.archive.action'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-81a0a36aa': '',
                    onClick: () => {
                      $.showCreateModal = true
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-81a0a36aa': '',
                        name: 'plus',
                        size: 'md',
                        className: 'views-admin-users-view__icon-5',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.users.createUser'))}
                </LiquidButton>
              }
            </>
          ),
        },
      })}
    >
      {
        <TablePageLayout
          {...ui.props({
            'data-s-81a0a36aa': '',
            slots: {
              filters: () => (
                <div data-s-81a0a36aa="" className="toolbar-surface toolbar-row">
                  {
                    <div data-s-81a0a36aa="" className="toolbar-group toolbar-group--grow">
                      {
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-3 users-search-box">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                name: 'search',
                                size: 'md',
                                className: 'views-admin-users-view__icon',
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-81a0a36aa': '',
                                  type: 'text',
                                  placeholder: $.t('admin.users.searchUsers'),
                                  className: 'views-admin-users-view__field input',
                                  onInput: $.handleSearch,
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.searchQuery,
                                  ($next: any) => {
                                    $.searchQuery = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {$.visibleFilters.has('role') ? (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-4">
                          {
                            <Select
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                options: [
                                  {
                                    value: '',
                                    label: $.t('admin.users.allRoles'),
                                  },
                                  {
                                    value: 'admin',
                                    label: $.t('admin.users.admin'),
                                  },
                                  {
                                    value: 'user',
                                    label: $.t('admin.users.user'),
                                  },
                                ],
                                onChange: $.applyFilter,
                                modelValue: $.filters.role,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.role = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {$.visibleFilters.has('status') ? (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-4">
                          {
                            <Select
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                options: [
                                  {
                                    value: '',
                                    label: $.t('admin.users.allStatus'),
                                  },
                                  {
                                    value: 'active',
                                    label: $.t('common.active'),
                                  },
                                  {
                                    value: 'disabled',
                                    label: $.t('admin.users.disabled'),
                                  },
                                ],
                                onChange: $.applyFilter,
                                modelValue: $.filters.status,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.status = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {$.visibleFilters.has('group') ? (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-5">
                          {
                            <Select
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                options: $.groupFilterOptions,
                                searchable: true,
                                creatable: true,
                                creatablePrefix: $.t('admin.users.fuzzySearch'),
                                searchPlaceholder: $.t('admin.users.searchAuthorizedGroups'),
                                onChange: $.applyFilter,
                                modelValue: $.filters.group,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.group = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {$.visibleFilters.has('apiKeyGroup') ? (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-5">
                          {
                            <Select
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                options: $.apiKeyGroupFilterOptions,
                                searchable: true,
                                searchPlaceholder: $.t('admin.users.searchApiKeyGroups'),
                                onChange: $.applyFilter,
                                modelValue: $.filters.apiKeyGroup,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.apiKeyGroup = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {ui.list($.activeAttributeFilters, (value, attrId) => (
                        <ui.Fragment key={attrId}>
                          {$.visibleFilters.has(`attr_${attrId}`) ? (
                            <div data-s-81a0a36aa="" className="views-admin-users-view__panel-6">
                              {['text', 'textarea', 'email', 'url', 'date'].includes(
                                $.getAttributeDefinition(attrId)?.type || 'text',
                              ) ? (
                                <input
                                  {...ui.dom({
                                    'data-s-81a0a36aa': '',
                                    value: value,
                                    onInput: (e: React.ChangeEvent<HTMLInputElement>) =>
                                      $.updateAttributeFilter(attrId, (e.target as HTMLInputElement).value),
                                    onKeyUp: ui.event(['enter'], $.applyFilter),
                                    placeholder: $.getAttributeDefinitionName(attrId),
                                    className: 'views-admin-users-view__field-2 input',
                                  })}
                                />
                              ) : $.getAttributeDefinition(attrId)?.type === 'number' ? (
                                <input
                                  {...ui.dom({
                                    'data-s-81a0a36aa': '',
                                    value: value,
                                    type: 'number',
                                    onInput: (e: React.ChangeEvent<HTMLInputElement>) =>
                                      $.updateAttributeFilter(attrId, (e.target as HTMLInputElement).value),
                                    onKeyUp: ui.event(['enter'], $.applyFilter),
                                    placeholder: $.getAttributeDefinitionName(attrId),
                                    className: 'views-admin-users-view__field-2 input',
                                  })}
                                />
                              ) : ['select', 'multi_select'].includes(
                                  $.getAttributeDefinition(attrId)?.type || '',
                                ) ? (
                                <div data-s-81a0a36aa="" className="views-admin-users-view__field-2">
                                  {
                                    <Select
                                      {...ui.props({
                                        'data-s-81a0a36aa': '',
                                        modelValue: value,
                                        options: [
                                          {
                                            value: '',
                                            label: $.getAttributeDefinitionName(attrId),
                                          },
                                          ...($.getAttributeDefinition(attrId)?.options || []),
                                        ],
                                        onUpdateModelValue: (val: any) => {
                                          $.updateAttributeFilter(attrId, String(val ?? ''))
                                          $.applyFilter()
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              ) : (
                                <input
                                  {...ui.dom({
                                    'data-s-81a0a36aa': '',
                                    value: value,
                                    onInput: (e: React.ChangeEvent<HTMLInputElement>) =>
                                      $.updateAttributeFilter(attrId, (e.target as HTMLInputElement).value),
                                    onKeyUp: ui.event(['enter'], $.applyFilter),
                                    placeholder: $.getAttributeDefinitionName(attrId),
                                    className: 'views-admin-users-view__field-2 input',
                                  })}
                                />
                              )}
                            </div>
                          ) : null}
                        </ui.Fragment>
                      ))}
                    </div>
                  }
                  {$.selectedCount > 0 ? (
                    <div data-s-81a0a36aa="" className="toolbar-group toolbar-group--end">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            variant: 'outline',
                            className: 'views-admin-users-view__action-3 btn btn-secondary',
                            'data-test': 'bulk-edit-limits',
                            onClick: () => {
                              $.showBulkEditModal = true
                            },
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                name: 'users',
                                size: 'md',
                                className: 'views-admin-users-view__icon-5',
                              })}
                            />
                          }{' '}
                          {ui.text(
                            $.t('admin.users.bulkLimits.action', {
                              count: $.selectedCount,
                            }),
                          )}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            variant: 'destructive',
                            className: 'views-admin-users-view__action-3 btn btn-danger',
                            'data-test': 'bulk-delete-users',
                            disabled: $.bulkDeleting,
                            onClick: $.openBulkDeleteDialog,
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                name: 'trash',
                                size: 'md',
                                className: 'views-admin-users-view__icon-5',
                              })}
                            />
                          }{' '}
                          {ui.text(
                            $.t('admin.users.bulkDelete.action', {
                              count: $.selectedCount,
                            }),
                          )}
                        </LiquidButton>
                      }
                    </div>
                  ) : null}
                </div>
              ),
              table: () => (
                <DataTable
                  {...ui.props({
                    'data-s-81a0a36aa': '',
                    ref: ctx.attach('usersTableRef', usersTableRef),
                    className: 'views-admin-users-view__table',
                    columns: $.columns,
                    data: $.users,
                    sorting: $.sorting,
                    loading: $.loading,
                    rowKey: 'id',
                    selectable: true,
                    selectedKeys: $.selectedIds,
                    selectionLabel: $.getUserSelectionLabel,
                    actionsCount: 7,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    sortStorageKey: $.USER_SORT_STORAGE_KEY,
                    onSort: $.handleSort,
                    onUpdateSelectedKeys: $.handleSelectedKeysUpdate,
                    slots: {
                      'cell-email': ({ value }: any) => (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-13">
                          {
                            <div data-s-81a0a36aa="" className="views-admin-users-view__panel-14">
                              {
                                <span data-s-81a0a36aa="" className="views-admin-users-view__text-2">
                                  {ui.text(value.charAt(0).toUpperCase())}
                                </span>
                              }
                            </div>
                          }
                          {
                            <span data-s-81a0a36aa="" className="views-admin-users-view__text-3">
                              {ui.text(value)}
                            </span>
                          }
                        </div>
                      ),
                      'cell-username': ({ value }: any) => (
                        <span data-s-81a0a36aa="" className="views-admin-users-view__text-4">
                          {ui.text(value || '-')}
                        </span>
                      ),
                      'cell-notes': ({ value }: any) => (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-15">
                          {value ? (
                            <span
                              {...ui.dom({
                                'data-s-81a0a36aa': '',
                                title: value.length > 30 ? value : undefined,
                                className: 'views-admin-users-view__text-5',
                              })}
                            >
                              {ui.text(value.length > 30 ? value.substring(0, 25) + '...' : value)}
                            </span>
                          ) : (
                            <span data-s-81a0a36aa="" className="views-admin-users-view__text-6">
                              {'-'}
                            </span>
                          )}
                        </div>
                      ),
                      ...Object.assign(
                        {},
                        ...$.attributeDefinitions
                          .filter((d) => d.enabled)
                          .map((def) => ({
                            [`cell-attr_${def.id}`]: ({ row }: any) => (
                              <div data-s-81a0a36aa="" className="views-admin-users-view__panel-15">
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-81a0a36aa': '',
                                      className: 'views-admin-users-view__text-7',
                                      title: $.getAttributeValue(row.id, def.id),
                                    })}
                                  >
                                    {ui.text($.getAttributeValue(row.id, def.id))}
                                  </span>
                                }
                              </div>
                            ),
                          })),
                      ),
                      'cell-role': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            'data-s-81a0a36aa': '',
                            className: ['badge', value === 'admin' ? 'badge-purple' : 'badge-gray'],
                          })}
                        >
                          {ui.text($.t('admin.users.roles.' + value))}
                        </span>
                      ),
                      'cell-groups': ({ row }: any) =>
                        $.allGroups.length > 0 ? (
                          <div data-s-81a0a36aa="" className="views-admin-users-view__panel-16">
                            {$.getUserGroups(row).exclusive.length > 0 ? (
                              <span
                                {...ui.dom({
                                  'data-s-81a0a36aa': '',
                                  className: 'views-admin-users-view__text-8',
                                  onClick: ui.event(['stop'], () => {
                                    $.toggleExpandedGroup(row.id)
                                  }),
                                })}
                              >
                                {
                                  <Icon
                                    {...ui.props({
                                      'data-s-81a0a36aa': '',
                                      name: 'shield',
                                      size: 'xs',
                                      className: 'views-admin-users-view__icon-6',
                                    })}
                                  />
                                }
                                {
                                  <span data-s-81a0a36aa="" className="views-admin-users-view__text-9">
                                    {ui.text($.getUserGroups(row).exclusive.length)}
                                  </span>
                                }
                                {
                                  <span data-s-81a0a36aa="" className="views-admin-users-view__text-10">
                                    {ui.text($.t('admin.users.exclusiveLabel'))}
                                  </span>
                                }
                                {$.expandedGroupUserId !== row.id ? (
                                  <div data-s-81a0a36aa="" className="views-admin-users-view__panel-17">
                                    {<div data-s-81a0a36aa="" className="views-admin-users-view__panel-18" />}
                                    {
                                      <div data-s-81a0a36aa="" className="views-admin-users-view__panel-19">
                                        {ui.list($.getUserGroups(row).exclusive, (g) => (
                                          <span key={g.id} data-s-81a0a36aa="">
                                            {ui.text(g.name)}
                                          </span>
                                        ))}
                                      </div>
                                    }
                                  </div>
                                ) : null}
                                {$.expandedGroupUserId === row.id ? (
                                  <div data-s-81a0a36aa="" className="views-admin-users-view__panel-20">
                                    {
                                      <div data-s-81a0a36aa="" className="views-admin-users-view__panel-21">
                                        {ui.text($.t('admin.users.clickToReplace'))}
                                      </div>
                                    }
                                    {ui.list($.getUserGroups(row).exclusive, (g) => (
                                      <div
                                        key={g.id}
                                        {...ui.dom({
                                          'data-s-81a0a36aa': '',
                                          className: 'views-admin-users-view__panel-22',
                                          onClick: ui.event(['stop'], () => {
                                            $.openGroupReplace(row, g)
                                          }),
                                        })}
                                      >
                                        {
                                          <Icon
                                            {...ui.props({
                                              'data-s-81a0a36aa': '',
                                              name: 'swap',
                                              size: 'xs',
                                              className: 'views-admin-users-view__icon-7',
                                            })}
                                          />
                                        }
                                        {
                                          <span
                                            data-s-81a0a36aa=""
                                            className="views-admin-users-view__text-11"
                                          >
                                            {ui.text(g.name)}
                                          </span>
                                        }
                                      </div>
                                    ))}
                                  </div>
                                ) : null}
                              </span>
                            ) : null}
                            {$.getUserGroups(row).publicGroups.length > 0 ? (
                              <span data-s-81a0a36aa="" className="views-admin-users-view__text-12">
                                {
                                  <Icon
                                    {...ui.props({
                                      'data-s-81a0a36aa': '',
                                      name: 'globe',
                                      size: 'xs',
                                      className: 'views-admin-users-view__icon-8',
                                    })}
                                  />
                                }
                                {
                                  <span data-s-81a0a36aa="" className="views-admin-users-view__text-13">
                                    {ui.text($.getUserGroups(row).publicGroups.length)}
                                  </span>
                                }
                                {
                                  <span data-s-81a0a36aa="" className="views-admin-users-view__text-14">
                                    {ui.text($.t('admin.users.publicLabel'))}
                                  </span>
                                }
                                {
                                  <div data-s-81a0a36aa="" className="views-admin-users-view__panel-23">
                                    {<div data-s-81a0a36aa="" className="views-admin-users-view__panel-18" />}
                                    {
                                      <div data-s-81a0a36aa="" className="views-admin-users-view__panel-19">
                                        {ui.list($.getUserGroups(row).publicGroups, (g) => (
                                          <span key={g.id} data-s-81a0a36aa="">
                                            {ui.text(g.name)}
                                          </span>
                                        ))}
                                      </div>
                                    }
                                  </div>
                                }
                              </span>
                            ) : null}
                            {$.getUserGroups(row).exclusive.length === 0 &&
                            $.getUserGroups(row).publicGroups.length === 0 ? (
                              <span data-s-81a0a36aa="" className="views-admin-users-view__text-15">
                                {'-'}
                              </span>
                            ) : null}
                          </div>
                        ) : (
                          <span data-s-81a0a36aa="" className="views-admin-users-view__text-15">
                            {'-'}
                          </span>
                        ),
                      'cell-subscriptions': ({ row }: any) =>
                        row.subscriptions && row.subscriptions.length > 0 ? (
                          <div data-s-81a0a36aa="" className="views-admin-users-view__panel-24">
                            {ui.list(row.subscriptions, (sub) => (
                              <GroupBadge
                                key={sub.id}
                                {...ui.props({
                                  'data-s-81a0a36aa': '',
                                  name: sub.group?.name || '',
                                  platform: sub.group?.platform,
                                  subscriptionType: sub.group?.subscription_type,
                                  rateMultiplier: sub.group?.rate_multiplier,
                                  daysRemaining: sub.expires_at ? $.getDaysRemaining(sub.expires_at) : null,
                                  title: sub.expires_at ? $.formatDateTime(sub.expires_at) : '',
                                })}
                              />
                            ))}
                          </div>
                        ) : (
                          <span data-s-81a0a36aa="" className="views-admin-users-view__text-16">
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-81a0a36aa': '',
                                  name: 'ban',
                                  size: 'xs',
                                  className: 'views-admin-users-view__icon-9',
                                })}
                              />
                            }
                            {<span data-s-81a0a36aa="">{ui.text($.t('admin.users.noSubscription'))}</span>}
                          </span>
                        ),
                      'cell-balance': ({ row }: any) => (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-13">
                          {
                            <div data-s-81a0a36aa="" className="views-admin-users-view__panel-25">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-81a0a36aa': '',
                                    variant: 'ghost',
                                    className: 'views-admin-users-view__action-4',
                                    onClick: () => {
                                      $.handleBalanceHistory(row)
                                    },
                                  })}
                                >
                                  {ui.text(
                                    $.formatPoints(
                                      (row.available_balance ?? 0) - (row.overdraft_amount ?? 0),
                                    ),
                                  )}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {
                            <button
                              {...ui.dom({
                                'data-s-81a0a36aa': '',
                                onClick: ui.event(['stop'], () => {
                                  $.handleDeposit(row)
                                }),
                                className: 'views-admin-users-view__action-5',
                                title: $.t('admin.users.deposit'),
                              })}
                            >
                              {ui.text($.t('admin.users.deposit'))}
                            </button>
                          }
                        </div>
                      ),
                      'cell-balance_platform_quota': ({ row }: any) => (
                        <LiquidButton
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            variant: 'ghost',
                            type: 'button',
                            className: 'views-admin-users-view__action-6',
                            title: $.t('admin.users.platformQuota.cellColumnTooltip'),
                            onClick: () => {
                              $.handlePlatformQuota(row)
                            },
                          })}
                        >
                          {
                            <UserPlatformQuotaCell
                              {...ui.props({ 'data-s-81a0a36aa': '', quotas: $.platformQuotaStats[row.id] })}
                            />
                          }
                        </LiquidButton>
                      ),
                      ...Object.assign(
                        {},
                        ...$.USAGE_COLUMN_KEYS.map((usageKey) => ({
                          [`header-${usageKey}`]: ({ column }: any) => (
                            <div data-s-81a0a36aa="" className="views-admin-users-view__panel-28">
                              {<span data-s-81a0a36aa="">{ui.text(column.label)}</span>}
                              {
                                <div
                                  data-s-81a0a36aa=""
                                  className="views-admin-users-view__panel-9 usage-sort-trigger"
                                >
                                  {
                                    <button
                                      {...ui.dom({
                                        'data-s-81a0a36aa': '',
                                        type: 'button',
                                        className: [
                                          'views-admin-users-view__action-7',
                                          $.usageSort && $.usageSort.key === usageKey
                                            ? 'views-admin-users-view__action-16'
                                            : 'views-admin-users-view__text-14',
                                        ],
                                        title: $.t('admin.users.sortBy'),
                                        'data-test': `usage-sort-trigger-${usageKey}`,
                                        onClick: ui.event(['stop'], () => {
                                          $.toggleUsageSortMenu(usageKey)
                                        }),
                                      })}
                                    >
                                      {$.usageSort && $.usageSort.key === usageKey ? (
                                        <span data-s-81a0a36aa="" className="views-admin-users-view__text-17">
                                          {ui.text(
                                            $.usageSort.metric === 'today'
                                              ? $.t('admin.users.today')
                                              : $.t('admin.users.total'),
                                          )}
                                        </span>
                                      ) : null}
                                      {$.usageSort && $.usageSort.key === usageKey ? (
                                        <svg
                                          {...ui.dom({
                                            'data-s-81a0a36aa': '',
                                            className: [
                                              'views-admin-users-view__icon-9',
                                              {
                                                'views-admin-users-view__icon-16':
                                                  $.usageSort.order === 'desc',
                                              },
                                            ],
                                            fill: 'currentColor',
                                            viewBox: '0 0 20 20',
                                          })}
                                        >
                                          {
                                            <path
                                              {...ui.dom({
                                                'data-s-81a0a36aa': '',
                                                fillRule: 'evenodd',
                                                d: 'M14.707 12.707a1 1 0 01-1.414 0L10 9.414l-3.293 3.293a1 1 0 01-1.414-1.414l4-4a1 1 0 011.414 0l4 4a1 1 0 010 1.414z',
                                                clipRule: 'evenodd',
                                              })}
                                            />
                                          }
                                        </svg>
                                      ) : (
                                        <svg
                                          data-s-81a0a36aa=""
                                          className="views-admin-users-view__icon-9"
                                          fill="currentColor"
                                          viewBox="0 0 20 20"
                                        >
                                          {
                                            <path
                                              data-s-81a0a36aa=""
                                              d="M10 3l-4 5h8l-4-5zM10 17l4-5H6l4 5z"
                                            />
                                          }
                                        </svg>
                                      )}
                                    </button>
                                  }
                                  {$.openUsageSortMenu === usageKey ? (
                                    <div data-s-81a0a36aa="" className="views-admin-users-view__panel-29">
                                      {ui.list(['today', 'total'] as const, (metric) => (
                                        <button
                                          key={metric}
                                          {...ui.dom({
                                            'data-s-81a0a36aa': '',
                                            type: 'button',
                                            className: [
                                              'views-admin-users-view__action-8',
                                              $.isUsageSortActive(usageKey, metric)
                                                ? 'views-admin-users-view__action-17'
                                                : 'views-admin-users-view__action-18',
                                            ],
                                            'data-test': `usage-sort-${usageKey}-${metric}`,
                                            onClick: ui.event(['stop'], () => {
                                              $.toggleUsageSort(usageKey, metric)
                                            }),
                                          })}
                                        >
                                          {
                                            <span data-s-81a0a36aa="">
                                              {ui.text(
                                                metric === 'today'
                                                  ? $.t('admin.users.today')
                                                  : $.t('admin.users.total'),
                                              )}
                                            </span>
                                          }
                                          {$.getUsageSortOrder(usageKey, metric) ? (
                                            <svg
                                              {...ui.dom({
                                                'data-s-81a0a36aa': '',
                                                className: [
                                                  'views-admin-users-view__icon-10',
                                                  {
                                                    'views-admin-users-view__icon-16':
                                                      $.getUsageSortOrder(usageKey, metric) === 'desc',
                                                  },
                                                ],
                                                fill: 'currentColor',
                                                viewBox: '0 0 20 20',
                                              })}
                                            >
                                              {
                                                <path
                                                  {...ui.dom({
                                                    'data-s-81a0a36aa': '',
                                                    fillRule: 'evenodd',
                                                    d: 'M14.707 12.707a1 1 0 01-1.414 0L10 9.414l-3.293 3.293a1 1 0 01-1.414-1.414l4-4a1 1 0 011.414 0l4 4a1 1 0 010 1.414z',
                                                    clipRule: 'evenodd',
                                                  })}
                                                />
                                              }
                                            </svg>
                                          ) : null}
                                        </button>
                                      ))}
                                    </div>
                                  ) : null}
                                </div>
                              }
                            </div>
                          ),
                        })),
                      ),
                      'cell-usage': ({ row }: any) => (
                        <PlatformUsageBreakdown
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            today: $.usageStats[row.id]?.today_actual_cost ?? 0,
                            total: $.usageStats[row.id]?.total_actual_cost ?? 0,
                            byPlatform: $.usageStats[row.id]?.by_platform,
                          })}
                        />
                      ),
                      'cell-usage_anthropic': ({ row }: any) => (
                        <PlatformCostCell
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            usage: $.getPlatformUsage(row.id, 'anthropic'),
                          })}
                        />
                      ),
                      'cell-usage_openai': ({ row }: any) => (
                        <PlatformCostCell
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            usage: $.getPlatformUsage(row.id, 'openai'),
                          })}
                        />
                      ),
                      'cell-concurrency': ({ row }: any) => (
                        <UserConcurrencyCell
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            current: row.current_concurrency ?? 0,
                            max: row.concurrency,
                          })}
                        />
                      ),
                      'cell-status': ({ value }: any) => (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-28">
                          {
                            <span
                              {...ui.dom({
                                'data-s-81a0a36aa': '',
                                className: [
                                  'views-admin-users-view__text-20',
                                  value === 'active'
                                    ? 'views-admin-users-view__text-22'
                                    : 'views-admin-users-view__text-23',
                                ],
                              })}
                            />
                          }
                          {
                            <span data-s-81a0a36aa="" className="views-admin-users-view__text-4">
                              {ui.text(
                                value === 'active' ? $.t('common.active') : $.t('admin.users.disabled'),
                              )}
                            </span>
                          }
                        </div>
                      ),
                      'cell-created_at': ({ value }: any) => (
                        <span data-s-81a0a36aa="" className="views-admin-users-view__text-18">
                          {ui.text($.formatDateTime(value))}
                        </span>
                      ),
                      'cell-last_used_at': ({ value }: any) => (
                        <span data-s-81a0a36aa="" className="views-admin-users-view__text-18">
                          {ui.text(value ? $.formatDateTime(value) : '-')}
                        </span>
                      ),
                      'cell-last_active_at': ({ value }: any) => (
                        <span data-s-81a0a36aa="" className="views-admin-users-view__text-18">
                          {ui.text(value ? $.formatDateTime(value) : '-')}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div data-s-81a0a36aa="" className="views-admin-users-view__panel-31">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleEdit(row)
                                },
                                className: 'views-admin-users-view__action-9',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-81a0a36aa': '', name: 'edit', size: 'sm' })} />}
                              {
                                <span data-s-81a0a36aa="" className="views-admin-users-view__text-19">
                                  {ui.text($.t('common.edit'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {row.role !== 'admin' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleToggleStatus(row)
                                },
                                className: [
                                  'views-admin-users-view__action-19',
                                  row.status === 'active'
                                    ? 'views-admin-users-view__action-20'
                                    : 'views-admin-users-view__action-21',
                                ],
                              })}
                            >
                              {row.status === 'active' ? (
                                <Icon {...ui.props({ 'data-s-81a0a36aa': '', name: 'ban', size: 'sm' })} />
                              ) : (
                                <Icon
                                  {...ui.props({ 'data-s-81a0a36aa': '', name: 'checkCircle', size: 'sm' })}
                                />
                              )}
                              {
                                <span data-s-81a0a36aa="" className="views-admin-users-view__text-19">
                                  {ui.text(
                                    row.status === 'active'
                                      ? $.t('admin.users.disable')
                                      : $.t('admin.users.enable'),
                                  )}
                                </span>
                              }
                            </LiquidButton>
                          ) : null}
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: ($event: any) => {
                                  $.openActionMenu(row, $event)
                                },
                                className: [
                                  'views-admin-users-view__action-10 action-menu-trigger',
                                  {
                                    'views-admin-users-view__action-22': $.activeMenuId === row.id,
                                  },
                                ],
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-81a0a36aa': '', name: 'more', size: 'sm' })} />}
                              {
                                <span data-s-81a0a36aa="" className="views-admin-users-view__text-19">
                                  {ui.text($.t('common.more'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                        </div>
                      ),
                      empty: () => (
                        <EmptyState
                          {...ui.props({
                            'data-s-81a0a36aa': '',
                            title: $.t('admin.users.noUsersYet'),
                            description: $.t('admin.users.createFirstUser'),
                            actionText: $.t('admin.users.createUser'),
                            onAction: () => {
                              $.showCreateModal = true
                            },
                          })}
                        />
                      ),
                    },
                  })}
                />
              ),
              pagination: () =>
                $.pagination.total > 0 ? (
                  <Pagination
                    {...ui.props({
                      'data-s-81a0a36aa': '',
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
        <ui.Portal {...ui.props({ 'data-s-81a0a36aa': '', to: 'body' })}>
          {$.activeMenuId !== null && $.menuPosition ? (
            <div
              {...ui.dom({
                'data-s-81a0a36aa': '',
                className: 'views-admin-users-view__panel-32 action-menu-content dropdown dropdown--portal',
                style: {
                  top: $.menuPosition.top + 'px',
                  left: $.menuPosition.left + 'px',
                },
              })}
            >
              {
                <div data-s-81a0a36aa="" className="views-admin-users-view__panel-33">
                  {ui.list($.users, (user) => (
                    <ui.Fragment key={user.id}>
                      {user.id === $.activeMenuId ? (
                        <>
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleViewApiKeys(user)
                                  $.closeActionMenu()
                                },
                                className: 'views-admin-users-view__action-11',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-81a0a36aa': '',
                                    name: 'key',
                                    size: 'sm',
                                    className: 'views-admin-users-view__icon-11',
                                    strokeWidth: 2,
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('admin.users.apiKeys'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleAllowedGroups(user)
                                  $.closeActionMenu()
                                },
                                className: 'views-admin-users-view__action-11',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-81a0a36aa': '',
                                    name: 'users',
                                    size: 'sm',
                                    className: 'views-admin-users-view__icon-11',
                                    strokeWidth: 2,
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('admin.users.groups'))}
                            </LiquidButton>
                          }
                          {<div data-s-81a0a36aa="" className="views-admin-users-view__panel-11" />}
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleDeposit(user)
                                  $.closeActionMenu()
                                },
                                className: 'views-admin-users-view__action-11',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-81a0a36aa': '',
                                    name: 'plus',
                                    size: 'sm',
                                    className: 'views-admin-users-view__icon-12',
                                    strokeWidth: 2,
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('admin.users.deposit'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleWithdraw(user)
                                  $.closeActionMenu()
                                },
                                className: 'views-admin-users-view__action-11',
                              })}
                            >
                              {
                                <svg
                                  data-s-81a0a36aa=""
                                  className="views-admin-users-view__icon-13"
                                  fill="none"
                                  viewBox="0 0 24 24"
                                  stroke="currentColor"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        'data-s-81a0a36aa': '',
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M20 12H4',
                                      })}
                                    />
                                  }
                                </svg>
                              }{' '}
                              {ui.text($.t('admin.users.withdraw'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handlePlatformQuota(user)
                                  $.closeActionMenu()
                                },
                                className: 'views-admin-users-view__action-11',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-81a0a36aa': '',
                                    name: 'chartBar',
                                    size: 'sm',
                                    className: 'views-admin-users-view__icon-11',
                                    strokeWidth: 2,
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('admin.users.platformQuota.menuItem'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleBalanceHistory(user)
                                  $.closeActionMenu()
                                },
                                className: 'views-admin-users-view__action-11',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-81a0a36aa': '',
                                    name: 'sparkles',
                                    size: 'sm',
                                    className: 'views-admin-users-view__icon-11',
                                    strokeWidth: 2,
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('admin.users.balanceHistory'))}
                            </LiquidButton>
                          }
                          {<div data-s-81a0a36aa="" className="views-admin-users-view__panel-11" />}
                          {user.role !== 'admin' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-81a0a36aa': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleDelete(user)
                                  $.closeActionMenu()
                                },
                                className: 'views-admin-users-view__action-12',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-81a0a36aa': '',
                                    name: 'trash',
                                    size: 'sm',
                                    strokeWidth: 2,
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('common.delete'))}
                            </LiquidButton>
                          ) : null}
                        </>
                      ) : null}
                    </ui.Fragment>
                  ))}
                </div>
              }
            </div>
          ) : null}
        </ui.Portal>
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showDeleteDialog,
            title: $.t('admin.users.deleteUser'),
            message: $.t('admin.users.deleteConfirm', {
              email: $.deletingUser?.email,
            }),
            danger: true,
            onConfirm: $.confirmDelete,
            onCancel: () => {
              $.showDeleteDialog = false
            },
          })}
        />
      }
      {<TotpStepUpDialog {...ui.props({ 'data-s-81a0a36aa': '', controller: $.deleteStepUp })} />}
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.bulkDeleteIds.length > 0,
            title: $.t('admin.users.bulkDelete.title'),
            message: $.t('admin.users.bulkDelete.confirm', {
              count: $.bulkDeleteIds.length,
            }),
            confirmText: $.t('common.delete'),
            danger: true,
            onConfirm: $.confirmBulkDelete,
            onCancel: () => {
              $.bulkDeleteIds = []
            },
          })}
        />
      }
      {
        <UserCreateModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showCreateModal,
            onClose: () => {
              $.showCreateModal = false
            },
            onSuccess: $.loadUsers,
          })}
        />
      }
      {
        <UserEditModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showEditModal,
            user: $.editingUser,
            onClose: $.closeEditModal,
            onSuccess: $.loadUsers,
          })}
        />
      }
      {
        <BulkEditUserModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showBulkEditModal,
            selectedIds: $.selectedIds,
            onClose: () => {
              $.showBulkEditModal = false
            },
            onSuccess: $.handleBulkLimitsSuccess,
          })}
        />
      }
      {
        <ArchivedUsersModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showArchivedUsersModal,
            onClose: () => {
              $.showArchivedUsersModal = false
            },
            onRestored: $.handleArchivedUserRestored,
          })}
        />
      }
      {
        <UserPlatformQuotaModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showPlatformQuotaModal,
            user: $.platformQuotaUser,
            onClose: $.closePlatformQuotaModal,
            onSuccess: $.loadUsers,
          })}
        />
      }
      {
        <UserApiKeysModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showApiKeysModal,
            user: $.viewingUser,
            onClose: $.closeApiKeysModal,
          })}
        />
      }
      {
        <UserAllowedGroupsModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showAllowedGroupsModal,
            user: $.allowedGroupsUser,
            onClose: $.closeAllowedGroupsModal,
            onSuccess: $.loadUsers,
          })}
        />
      }
      {
        <UserBalanceModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showBalanceModal,
            user: $.balanceUser,
            operation: $.balanceOperation,
            onClose: $.closeBalanceModal,
            onSuccess: $.loadUsers,
          })}
        />
      }
      {
        <GroupReplaceModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showGroupReplaceModal,
            user: $.groupReplaceUser,
            oldGroup: $.groupReplaceOldGroup,
            allGroups: $.allGroups,
            onClose: $.closeGroupReplaceModal,
            onSuccess: $.loadUsers,
          })}
        />
      }
      {
        <UserAttributesConfigModal
          {...ui.props({
            'data-s-81a0a36aa': '',
            show: $.showAttributesModal,
            onClose: $.handleAttributesModalClose,
          })}
        />
      }
    </AppLayout>
  )
})
