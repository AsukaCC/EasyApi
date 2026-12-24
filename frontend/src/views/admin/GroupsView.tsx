import { RouterLink } from '@/router/navigation'
import { gatewayPaths } from '@/router/gateway'
import { buttonVariants, LiquidButton, LiquidSwitch, LiquidInput, LiquidTextarea, LiquidCheckboxField } from '@/components/liquid'
import { Badge } from '@asukacc/liquid-sc/badge'
import { GroupColorField, GroupColorPicker, groupColor, nextGroupColor } from '@/components/admin/group/GroupColor'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from '@asukacc/liquid-sc/dropdown-menu'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { formatDateValue } from '@/utils/datetime'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useOnboardingStore } from '@/stores/onboarding'
import { adminAPI } from '@/api/admin'
import type { AdminGroup, GroupPlatform, SubscriptionType } from '@/types'
import type { Column } from '@/components/common/types'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import HelpTooltip from '@/components/common/HelpTooltip'
import EmptyState from '@/components/common/EmptyState'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import GroupDynamicRatesModal from '@/components/admin/group/GroupDynamicRatesModal'
import GroupRPMOverridesModal from '@/components/admin/group/GroupRPMOverridesModal'
import GroupTranslationsFields from '@/components/admin/group/GroupTranslationsFields'
import type { GroupI18n } from '@/types'
import GroupCapacityBadge from '@/components/common/GroupCapacityBadge'
import OpenAIFastPolicyFields from '@/components/admin/group/OpenAIFastPolicyFields'
import { SortableList } from '@/ui/browser'
import { createStableObjectKeyResolver } from '@/utils/stableObjectKey'
import { extractApiErrorMessage } from '@/utils/apiError'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { formatPoints } from '@/utils/format'
import {
  createDefaultMessagesDispatchFormState,
  messagesDispatchConfigToFormState,
  messagesDispatchFormStateToConfig,
  resetMessagesDispatchFormState,
  type MessagesDispatchMappingRow,
} from './groupsMessagesDispatch'
import {
  buildModelsListConfig,
  buildModelsListPatch,
  createModelsListState as createInitialModelsListState,
  invertModelsListSelection,
  moveModelsListItem,
  selectAllModelsListItems,
  setModelsListCandidates,
} from './groupsModelsList'
import { createModelsListCandidatesTracker } from './groupsModelsListCandidates'
import { normalizeGroupOpenAIFast, supportsGroupOpenAIFast } from './groupsOpenAIFast'
import './GroupsView.css'

import * as ui from '@/ui/view'

export default ui.view('GroupsView', [], [], [], () => {
  const { t, locale } = useI18n()
  const appStore = useAppStore()
  const onboardingStore = useOnboardingStore()

  const ALWAYS_VISIBLE_COLUMNS = new Set(['name', 'actions'])
  // Default hidden columns (hidden on first load / after schema bumps).
  const DEFAULT_HIDDEN_COLUMNS = ['id']
  const HIDDEN_COLUMNS_KEY = 'group-hidden-columns'
  // Bump when adding new default-hidden columns so existing admins pick them up once.
  const COLUMN_SETTINGS_VERSION_KEY = 'group-column-settings-version'
  const COLUMN_SETTINGS_VERSION = 2
  const VERSION_NEW_HIDDEN_COLUMNS: Record<number, string[]> = {
    2: ['id'],
  }

  const allColumns = computed<Column[]>(() => [
    { key: 'name', label: t('admin.groups.columns.name'), sortable: true },
    { key: 'color', label: t('admin.groups.columns.color'), align: 'center', width: '4rem', sortable: false },
    { key: 'id', label: t('admin.groups.columns.id'), sortable: true },
    {
      key: 'rate_multiplier',
      label: t('admin.groups.columns.rateMultiplier'),
      sortable: true,
    },
    {
      key: 'is_exclusive',
      label: t('admin.groups.columns.type'),
      sortable: true,
    },
    { key: 'status', label: t('admin.groups.columns.status'), sortable: true },
    {
      key: 'account_count',
      label: t('admin.groups.columns.accounts'),
      sortable: true,
    },
    {
      key: 'capacity',
      label: t('admin.groups.columns.capacity'),
      sortable: false,
    },
    { key: 'usage', label: t('admin.groups.columns.usage'), sortable: false },
    { key: 'updated_at', label: t('admin.groups.columns.updatedAt'), sortable: false },
    { key: 'actions', label: t('admin.groups.columns.actions'), sortable: false },
  ])

  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => !ALWAYS_VISIBLE_COLUMNS.has(col.key)),
  )
  const hiddenColumns = reactive<Set<string>>(new Set())

  const getValidHiddenColumnKeys = () => new Set(toggleableColumns.value.map((col) => col.key))

  const loadSavedColumns = () => {
    hiddenColumns.clear()
    try {
      const saved = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      const validKeys = getValidHiddenColumnKeys()

      if (saved) {
        const parsed = JSON.parse(saved)
        if (Array.isArray(parsed)) {
          parsed
            .filter((key): key is string => typeof key === 'string' && validKeys.has(key))
            .forEach((key) => hiddenColumns.add(key))
        }

        // Existing admins: auto-hide columns newly added as default-hidden.
        const storedVersion = Number(localStorage.getItem(COLUMN_SETTINGS_VERSION_KEY) ?? '1')
        if (storedVersion < COLUMN_SETTINGS_VERSION) {
          let mutated = false
          for (let v = storedVersion + 1; v <= COLUMN_SETTINGS_VERSION; v++) {
            for (const key of VERSION_NEW_HIDDEN_COLUMNS[v] ?? []) {
              if (validKeys.has(key) && !hiddenColumns.has(key)) {
                hiddenColumns.add(key)
                mutated = true
              }
            }
          }
          if (mutated) {
            saveColumnsToStorage()
          } else {
            localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
          }
        }
      } else {
        DEFAULT_HIDDEN_COLUMNS.forEach((key) => {
          if (validKeys.has(key)) hiddenColumns.add(key)
        })
        saveColumnsToStorage()
      }
    } catch (error) {
      console.error('Failed to load group column settings:', error)
      DEFAULT_HIDDEN_COLUMNS.forEach((key) => hiddenColumns.add(key))
    }
  }

  const saveColumnsToStorage = () => {
    try {
      const validKeys = getValidHiddenColumnKeys()
      const keys = [...hiddenColumns].filter((key) => validKeys.has(key))
      localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify(keys))
      localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
    } catch (error) {
      console.error('Failed to save group column settings:', error)
    }
  }

  const isColumnVisible = (key: string) => !hiddenColumns.has(key)
  const hasVisibleUsageSummaryConsumer = computed(
    () => isColumnVisible('usage'),
  )
  const hasVisibleCapacityColumn = computed(() => isColumnVisible('capacity'))

  const toggleColumn = (key: string) => {
    const validKeys = getValidHiddenColumnKeys()
    if (!validKeys.has(key)) return

    const wasHidden = hiddenColumns.has(key)
    if (wasHidden) {
      hiddenColumns.delete(key)
    } else {
      hiddenColumns.add(key)
    }
    saveColumnsToStorage()

    if (wasHidden && key === 'usage') {
      loadUsageSummary()
    }
    if (wasHidden && key === 'capacity') {
      loadCapacitySummary()
    }
  }

  const columns = computed<Column[]>(() =>
    allColumns.value.filter((col) => ALWAYS_VISIBLE_COLUMNS.has(col.key) || !hiddenColumns.has(col.key)),
  )

  if (typeof window !== 'undefined') {
    loadSavedColumns()
  }

  // Filter options
  const statusOptions = computed(() => [
    { value: '', label: t('admin.groups.allStatus') },
    { value: 'active', label: t('admin.accounts.status.active') },
    { value: 'inactive', label: t('admin.accounts.status.inactive') },
  ])

  const exclusiveOptions = computed(() => [
    { value: '', label: t('admin.groups.allGroups') },
    { value: 'true', label: t('admin.groups.exclusive') },
    { value: 'false', label: t('admin.groups.nonExclusive') },
  ])

  const editStatusOptions = computed(() => [
    { value: 'active', label: t('admin.accounts.status.active') },
    { value: 'inactive', label: t('admin.accounts.status.inactive') },
  ])

  const copyAccountsGroupLabel = (g: AdminGroup) => {
    const count = g.account_count || 0
    const platform = t('admin.groups.platforms.' + g.platform)
    return `${g.name} - ${platform} (${t('admin.groups.accountsCount', { count })})`
  }

  const copyAccountsGroupOptions = computed(() => {
    const eligibleGroups = groups.value.filter((g) => g.platform === 'openai' && (g.account_count || 0) > 0)
    return eligibleGroups.map((g) => ({
      value: g.id,
      label: copyAccountsGroupLabel(g),
    }))
  })

  const copyAccountsGroupOptionsForEdit = computed(() => {
    const currentId = editingGroup.value?.id
    const eligibleGroups = groups.value.filter(
      (g) => g.platform === 'openai' && (g.account_count || 0) > 0 && g.id !== currentId,
    )
    return eligibleGroups.map((g) => ({
      value: g.id,
      label: copyAccountsGroupLabel(g),
    }))
  })

  const groups = ref<AdminGroup[]>([])
  const loading = ref(true)
  const sorting = ref(false)
  type GroupUsageSummary = {
    today_cost: number
    yesterday_cost: number
    total_cost: number
  }

  const usageMap = ref<Map<string, GroupUsageSummary>>(new Map())
  const usageLoading = ref(false)
  const capacityMap = ref<
    Map<
      string,
      {
        concurrencyUsed: number
        concurrencyMax: number
        sessionsUsed: number
        sessionsMax: number
        rpmUsed: number
        rpmMax: number
      }
    >
  >(new Map())
  const searchQuery = ref('')
  const filters = reactive({
    status: '',
    is_exclusive: '',
  })
  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
    pages: 0,
  })
  const sortState = reactive({
    sort_by: 'sort_order',
    sort_order: 'asc' as 'asc' | 'desc',
  })

  let abortController: AbortController | null = null

  const showCreateModal = ref(false)
  const showEditModal = ref(false)
  const showDeleteDialog = ref(false)
  const pendingLiveForm = ref<'create' | 'edit' | null>(null)
  const showUnsupportedLiveConfirm = computed(() => pendingLiveForm.value !== null)
  const liveCapability = ref<{ supported: boolean; reason?: string } | null>(null)
  let liveCapabilityRequest: Promise<{
    supported: boolean
    reason?: string
  }> | null = null
  const showSortModal = ref(false)
  const submitting = ref(false)
  const sortSubmitting = ref(false)
  const editingGroup = ref<AdminGroup | null>(null)
  const deletingGroup = ref<AdminGroup | null>(null)
  const duplicatingGroupIds = reactive(new Set<string>())
  const togglingStatusIds = reactive(new Set<string>())
  const savingColorIds = reactive(new Set<string>())
  const showDynamicRatesModal = ref(false)
  const dynamicRatesGroup = ref<AdminGroup | null>(null)
  const showRPMOverridesModal = ref(false)
  const rpmOverridesGroup = ref<AdminGroup | null>(null)
  const sortableGroups = ref<AdminGroup[]>([])
  const createMessagesDispatchDefaults = createDefaultMessagesDispatchFormState()
  const editMessagesDispatchDefaults = createDefaultMessagesDispatchFormState()
  const createModelsListState = reactive(createInitialModelsListState())
  const editModelsListState = reactive(createInitialModelsListState())
  let editListCandidates: string[] = []
  const createModelsListLoading = ref(false)
  const editModelsListLoading = ref(false)
  const modelsListCandidatesTracker = createModelsListCandidatesTracker()
  const createModelsListSelectedCount = computed(
    () => createModelsListState.items.filter((item) => item.selected).length,
  )
  const editModelsListSelectedCount = computed(
    () => editModelsListState.items.filter((item) => item.selected).length,
  )

  const createForm = reactive({
    i18n: {} as GroupI18n,
    name: '',
    color: '',
    description: '',
    platform: 'openai' as const,
    rate_multiplier: 1.0,
    is_exclusive: false,
    subscription_type: 'standard' as SubscriptionType,
    daily_limit_points: null as number | null,
    weekly_limit_points: null as number | null,
    monthly_limit_points: null as number | null,
    allow_image_generation: false,
    // 高峰时段倍率配置
    peak_rate_enabled: false,
    peak_start: '',
    peak_end: '',
    peak_rate_multiplier: 1.0,
    // OpenAI Messages 调度配置（仅 openai 平台使用）
    allow_messages_dispatch: false,
    allow_live: false,
    ccs_codex_ws_enabled: false,
    opus_mapped_model: createMessagesDispatchDefaults.opus_mapped_model,
    sonnet_mapped_model: createMessagesDispatchDefaults.sonnet_mapped_model,
    haiku_mapped_model: createMessagesDispatchDefaults.haiku_mapped_model,
    exact_model_mappings: [] as MessagesDispatchMappingRow[],
    // 从分组复制账号
    copy_accounts_from_group_ids: [] as string[],
    // 分组级 RPM 限制（每用户每分钟最大请求数；0 = 不限制）
    rpm_limit: 0 as number,
    force_openai_fast: false,
    force_openai_ultrafast: false,
    free_openai_fast: false,
  })

  const resolveCreateMessagesDispatchRowKey = createStableObjectKeyResolver<MessagesDispatchMappingRow>(
    'create-messages-dispatch-row',
  )
  const resolveEditMessagesDispatchRowKey = createStableObjectKeyResolver<MessagesDispatchMappingRow>(
    'edit-messages-dispatch-row',
  )

  const getCreateMessagesDispatchRowKey = (row: MessagesDispatchMappingRow) =>
    resolveCreateMessagesDispatchRowKey(row)
  const getEditMessagesDispatchRowKey = (row: MessagesDispatchMappingRow) =>
    resolveEditMessagesDispatchRowKey(row)

  const resetModelsListState = (
    state: typeof createModelsListState,
    config?: Parameters<typeof createInitialModelsListState>[0],
  ) => {
    const fresh = createInitialModelsListState(config)
    state.enabled = fresh.enabled
    state.savedModels = fresh.savedModels
    state.items = fresh.items
  }

  const loadModelsListCandidates = async (
    mode: 'create' | 'edit',
    groupID: string | null,
    platform: GroupPlatform,
  ) => {
    const request = { mode, groupID, platform }
    const requestID = modelsListCandidatesTracker.next(request)
    const state = mode === 'create' ? createModelsListState : editModelsListState
    const loadingRef = mode === 'create' ? createModelsListLoading : editModelsListLoading
    loadingRef.value = true
    try {
      const models = await adminAPI.groups.getModelsListCandidates(groupID, platform)
      if (!modelsListCandidatesTracker.isCurrent(requestID, request)) {
        return
      }
      if (mode === 'edit') editListCandidates = models
      setModelsListCandidates(state, models)
    } catch (error) {
      if (!modelsListCandidatesTracker.isCurrent(requestID, request)) {
        return
      }
      console.error('Error loading group models list candidates:', error)
    } finally {
      if (modelsListCandidatesTracker.isCurrent(requestID, request)) {
        loadingRef.value = false
      }
    }
  }

  const moveCreateModelsListItem = (fromIndex: number, toIndex: number) => {
    moveModelsListItem(createModelsListState, fromIndex, toIndex)
  }

  const moveEditModelsListItem = (fromIndex: number, toIndex: number) => {
    moveModelsListItem(editModelsListState, fromIndex, toIndex)
  }

  const editForm = reactive({
    i18n: {} as GroupI18n,
    name: '',
    color: '',
    description: '',
    platform: 'openai' as const,
    rate_multiplier: 1.0,
    is_exclusive: false,
    status: 'active' as 'active' | 'inactive',
    subscription_type: 'standard' as SubscriptionType,
    daily_limit_points: null as number | null,
    weekly_limit_points: null as number | null,
    monthly_limit_points: null as number | null,
    allow_image_generation: false,
    // 高峰时段倍率配置
    peak_rate_enabled: false,
    peak_start: '',
    peak_end: '',
    peak_rate_multiplier: 1.0,
    // OpenAI Messages 调度配置（仅 openai 平台使用）
    allow_messages_dispatch: false,
    allow_live: false,
    ccs_codex_ws_enabled: false,
    default_mapped_model: '',
    opus_mapped_model: editMessagesDispatchDefaults.opus_mapped_model,
    sonnet_mapped_model: editMessagesDispatchDefaults.sonnet_mapped_model,
    haiku_mapped_model: editMessagesDispatchDefaults.haiku_mapped_model,
    exact_model_mappings: [] as MessagesDispatchMappingRow[],
    // 从分组复制账号
    copy_accounts_from_group_ids: [] as string[],
    // 分组级 RPM 限制（每用户每分钟最大请求数；0 = 不限制）
    rpm_limit: 0 as number,
    force_openai_fast: false,
    force_openai_ultrafast: false,
    free_openai_fast: false,
  })

  // 根据分组类型返回不同的删除确认消息
  const deleteConfirmMessage = computed(() => {
    if (!deletingGroup.value) {
      return ''
    }
    if (deletingGroup.value.subscription_type === 'subscription') {
      return t('admin.groups.deleteConfirmSubscription', {
        name: deletingGroup.value.name,
      })
    }
    return t('admin.groups.deleteConfirm', { name: deletingGroup.value.name })
  })

  const loadLiveCapability = async () => {
    if (liveCapability.value) return liveCapability.value
    if (!liveCapabilityRequest) {
      liveCapabilityRequest = adminAPI.groups
        .getLiveCapability()
        .catch(() => ({ supported: false }))
        .finally(() => {
          liveCapabilityRequest = null
        })
    }
    liveCapability.value = await liveCapabilityRequest
    return liveCapability.value ?? { supported: false }
  }

  const toggleLive = async (target: 'create' | 'edit') => {
    const form = target === 'create' ? createForm : editForm
    if (form.allow_live) {
      form.allow_live = false
      return
    }
    const capability = await loadLiveCapability()
    if (capability.supported) {
      form.allow_live = true
      return
    }
    pendingLiveForm.value = target
  }

  const confirmUnsupportedLive = () => {
    if (pendingLiveForm.value === 'create') createForm.allow_live = true
    if (pendingLiveForm.value === 'edit') editForm.allow_live = true
    pendingLiveForm.value = null
  }

  const cancelUnsupportedLive = () => {
    pendingLiveForm.value = null
  }

  const loadGroups = () => fetchGroups(false)
  const fetchGroups = async (forSort: boolean) => {
    sorting.value = forSort
    if (abortController) {
      abortController.abort()
    }
    const currentController = new AbortController()
    abortController = currentController
    const { signal } = currentController
    loading.value = true
    try {
      const response = await adminAPI.groups.list(
        pagination.page,
        pagination.page_size,
        {
          status: filters.status as any,
          is_exclusive: filters.is_exclusive ? filters.is_exclusive === 'true' : undefined,
          search: searchQuery.value.trim() || undefined,
          sort_by: sortState.sort_by,
          sort_order: sortState.sort_order,
        },
        { signal },
      )
      if (signal.aborted) return
      groups.value = response.items
      pagination.total = response.total
      pagination.pages = response.pages
      if (hasVisibleUsageSummaryConsumer.value) {
        loadUsageSummary()
      } else {
        usageLoading.value = false
      }
      if (hasVisibleCapacityColumn.value) {
        loadCapacitySummary()
      }
    } catch (error: any) {
      if (signal.aborted || error?.name === 'AbortError' || error?.code === 'ERR_CANCELED') {
        return
      }
      appStore.showError(t('admin.groups.failedToLoad'))
      console.error('Error loading groups:', error)
    } finally {
      if (abortController === currentController && !signal.aborted) {
        loading.value = false
        sorting.value = false
      }
    }
  }

  const groupLimitPoints = (group: AdminGroup, window: 'daily' | 'weekly' | 'monthly'): number =>
    group[`${window}_limit_points`] ?? group[`${window}_limit_usd`] ?? 0

  const getQuotaUsageClass = (used: number, limit: number | null | undefined): string => {
    if (!limit || limit <= 0) {
      return 'views-admin-groups-view__state'
    }
    const ratio = used / limit
    if (ratio >= 1) {
      return 'views-admin-groups-view__state-2'
    }
    if (ratio >= 0.8) {
      return 'views-admin-groups-view__state-3'
    }
    return 'views-admin-groups-view__state'
  }

  const loadUsageSummary = async () => {
    if (!hasVisibleUsageSummaryConsumer.value) {
      usageLoading.value = false
      return
    }
    usageLoading.value = true
    try {
      const data = await adminAPI.groups.getUsageSummary()
      const map = new Map<string, GroupUsageSummary>()
      for (const item of data) {
        map.set(item.group_id, {
          today_cost: item.today_cost,
          yesterday_cost: item.yesterday_cost,
          total_cost: item.total_cost,
        })
      }
      usageMap.value = map
    } catch (error) {
      console.error('Error loading group usage summary:', error)
    } finally {
      usageLoading.value = false
    }
  }

  const isUsageSummaryPending = (groupId: string) => usageLoading.value && !usageMap.value.has(groupId)

  const loadCapacitySummary = async () => {
    if (!hasVisibleCapacityColumn.value) {
      return
    }
    try {
      const data = await adminAPI.groups.getCapacitySummary()
      const map = new Map<
        string,
        {
          concurrencyUsed: number
          concurrencyMax: number
          sessionsUsed: number
          sessionsMax: number
          rpmUsed: number
          rpmMax: number
        }
      >()
      for (const item of data) {
        map.set(item.group_id, {
          concurrencyUsed: item.concurrency_used,
          concurrencyMax: item.concurrency_max,
          sessionsUsed: item.sessions_used,
          sessionsMax: item.sessions_max,
          rpmUsed: item.rpm_used,
          rpmMax: item.rpm_max,
        })
      }
      capacityMap.value = map
    } catch (error) {
      console.error('Error loading group capacity summary:', error)
    }
  }

  let searchTimeout: ReturnType<typeof setTimeout>
  const handleSearch = () => {
    clearTimeout(searchTimeout)
    searchTimeout = setTimeout(() => {
      pagination.page = 1
      loadGroups()
    }, 300)
  }

  const handleFilterChange = () => {
    pagination.page = 1
    loadGroups()
  }

  const handlePageChange = (page: number) => {
    pagination.page = page
    loadGroups()
  }

  const handlePageSizeChange = (pageSize: number) => {
    pagination.page_size = pageSize
    pagination.page = 1
    loadGroups()
  }

  const handleSort = (key: string, order: 'asc' | 'desc') => {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    loadGroups()
  }

  const openCreateModal = () => {
    createForm.color = nextGroupColor(groups.value)
    showCreateModal.value = true
    loadModelsListCandidates('create', null, createForm.platform)
  }

  const closeCreateModal = () => {
    showCreateModal.value = false
    createForm.name = ''
    createForm.i18n = {}
    createForm.description = ''
    createForm.platform = 'openai'
    createForm.rate_multiplier = 1.0
    createForm.is_exclusive = false
    createForm.subscription_type = 'standard'
    createForm.daily_limit_points = null
    createForm.weekly_limit_points = null
    createForm.monthly_limit_points = null
    createForm.allow_image_generation = false
    createForm.peak_rate_enabled = false
    createForm.peak_start = ''
    createForm.peak_end = ''
    createForm.peak_rate_multiplier = 1.0
    resetMessagesDispatchFormState(createForm)
    createForm.allow_live = false
    createForm.ccs_codex_ws_enabled = false
    createForm.copy_accounts_from_group_ids = []
    createForm.rpm_limit = 0
    createForm.force_openai_fast = false
    createForm.force_openai_ultrafast = false
    createForm.free_openai_fast = false
    resetModelsListState(createModelsListState)
  }

  const normalizeOptionalLimit = (value: number | string | null | undefined): number | null => {
    if (value === null || value === undefined) {
      return null
    }

    if (typeof value === 'string') {
      const trimmed = value.trim()
      if (!trimmed) {
        return null
      }
      const parsed = Number(trimmed)
      return Number.isFinite(parsed) && parsed > 0 ? parsed : null
    }

    return Number.isFinite(value) && value > 0 ? value : null
  }

  const normalizeRateMultiplier = (value: number | string | null | undefined): number => {
    if (value === null || value === undefined || value === '') {
      return 1
    }
    const parsed = Number(value)
    return Number.isFinite(parsed) && parsed >= 0 ? parsed : 1
  }

  const handleCreateGroup = async () => {
    if (!createForm.name.trim()) {
      appStore.showError(t('admin.groups.nameRequired'))
      return
    }
    submitting.value = true
    try {
      const requestData = {
        ...createForm,
        force_openai_fast: normalizeGroupOpenAIFast(createForm.platform, createForm.force_openai_fast),
        force_openai_ultrafast: normalizeGroupOpenAIFast(
          createForm.platform,
          createForm.force_openai_ultrafast,
        ),
        free_openai_fast: normalizeGroupOpenAIFast(createForm.platform, createForm.free_openai_fast),
        daily_limit_points: normalizeOptionalLimit(createForm.daily_limit_points as number | string | null),
        weekly_limit_points: normalizeOptionalLimit(createForm.weekly_limit_points as number | string | null),
        monthly_limit_points: normalizeOptionalLimit(
          createForm.monthly_limit_points as number | string | null,
        ),
        models_list_config: buildModelsListConfig(createModelsListState),
        messages_dispatch_model_config: messagesDispatchFormStateToConfig({
          allow_messages_dispatch: createForm.allow_messages_dispatch,
          opus_mapped_model: createForm.opus_mapped_model,
          sonnet_mapped_model: createForm.sonnet_mapped_model,
          haiku_mapped_model: createForm.haiku_mapped_model,
          exact_model_mappings: createForm.exact_model_mappings,
        }),
      }
      // v-model.number 清空输入框时产生 ""，转为 null 让后端设为无限制
      const emptyToNull = (v: any) => (v === '' ? null : v)
      requestData.daily_limit_points = emptyToNull(requestData.daily_limit_points)
      requestData.weekly_limit_points = emptyToNull(requestData.weekly_limit_points)
      requestData.monthly_limit_points = emptyToNull(requestData.monthly_limit_points)
      requestData.peak_rate_enabled = createForm.peak_rate_enabled
      requestData.peak_start = createForm.peak_start
      requestData.peak_end = createForm.peak_end
      requestData.peak_rate_multiplier = normalizeRateMultiplier(createForm.peak_rate_multiplier)
      await adminAPI.groups.create(requestData)
      appStore.showSuccess(t('admin.groups.groupCreated'))
      closeCreateModal()
      loadGroups()
      // Only advance tour if active, on submit step, and creation succeeded
      if (onboardingStore.isCurrentStep('[data-tour="group-form-submit"]')) {
        onboardingStore.nextStep(500)
      }
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.groups.failedToCreate'))
      console.error('Error creating group:', error)
      // Don't advance tour on error
    } finally {
      submitting.value = false
    }
  }

  const handleEdit = async (group: AdminGroup) => {
    editingGroup.value = group
    editForm.name = group.name
    editForm.color = groupColor(group)
    editForm.i18n = Object.fromEntries(
      Object.entries(group.i18n || {}).map(([locale, text]) => [locale, { ...text }]),
    )
    editForm.description = group.description || ''
    editForm.platform = 'openai'
    editForm.rate_multiplier = group.rate_multiplier
    editForm.is_exclusive = group.subscription_type === 'subscription' || group.is_exclusive
    editForm.status = group.status
    editForm.subscription_type = 'standard'
    editForm.daily_limit_points = group.daily_limit_points ?? group.daily_limit_usd
    editForm.weekly_limit_points = group.weekly_limit_points ?? group.weekly_limit_usd
    editForm.monthly_limit_points = group.monthly_limit_points ?? group.monthly_limit_usd
    editForm.allow_image_generation = group.allow_image_generation ?? false
    editForm.peak_rate_enabled = false
    editForm.peak_start = group.peak_start ?? ''
    editForm.peak_end = group.peak_end ?? ''
    editForm.peak_rate_multiplier = group.peak_rate_multiplier ?? 1.0
    const messagesDispatchFormState = messagesDispatchConfigToFormState(group.messages_dispatch_model_config)
    editForm.allow_messages_dispatch =
      group.allow_messages_dispatch || messagesDispatchFormState.allow_messages_dispatch
    editForm.allow_live = group.allow_live ?? false
    editForm.ccs_codex_ws_enabled = group.ccs_codex_ws_enabled ?? false
    editForm.opus_mapped_model = messagesDispatchFormState.opus_mapped_model
    editForm.sonnet_mapped_model = messagesDispatchFormState.sonnet_mapped_model
    editForm.haiku_mapped_model = messagesDispatchFormState.haiku_mapped_model
    editForm.exact_model_mappings = messagesDispatchFormState.exact_model_mappings
    editForm.copy_accounts_from_group_ids = [] // 复制账号字段每次编辑时重置为空
    editForm.rpm_limit = group.rpm_limit ?? 0
    editForm.force_openai_fast = supportsGroupOpenAIFast(group.platform)
      ? (group.force_openai_fast ?? false)
      : false
    editForm.force_openai_ultrafast = supportsGroupOpenAIFast(group.platform)
      ? (group.force_openai_ultrafast ?? false)
      : false
    editForm.free_openai_fast = supportsGroupOpenAIFast(group.platform)
      ? (group.free_openai_fast ?? false)
      : false
    editListCandidates = []
    resetModelsListState(editModelsListState, group.models_list_config)
    loadModelsListCandidates('edit', group.id, group.platform)
    showEditModal.value = true
  }

  const closeEditModal = () => {
    showEditModal.value = false
    editingGroup.value = null
    editForm.copy_accounts_from_group_ids = []
    editForm.peak_rate_enabled = false
    editForm.peak_start = ''
    editForm.peak_end = ''
    editForm.peak_rate_multiplier = 1.0
    editForm.force_openai_fast = false
    editForm.force_openai_ultrafast = false
    editForm.free_openai_fast = false
    resetMessagesDispatchFormState(editForm)
    editForm.allow_live = false
    editForm.ccs_codex_ws_enabled = false
    resetModelsListState(editModelsListState)
  }

  const handleUpdateGroup = async () => {
    if (!editingGroup.value) return
    if (!editForm.name.trim()) {
      appStore.showError(t('admin.groups.nameRequired'))
      return
    }
    submitting.value = true
    try {
      const payload = {
        ...editForm,
        ...buildModelsListPatch(editModelsListState, editingGroup.value.models_list_config, editListCandidates),
        force_openai_fast: normalizeGroupOpenAIFast(editForm.platform, editForm.force_openai_fast),
        force_openai_ultrafast: normalizeGroupOpenAIFast(editForm.platform, editForm.force_openai_ultrafast),
        free_openai_fast: normalizeGroupOpenAIFast(editForm.platform, editForm.free_openai_fast),
        daily_limit_points: normalizeOptionalLimit(editForm.daily_limit_points as number | string | null),
        weekly_limit_points: normalizeOptionalLimit(editForm.weekly_limit_points as number | string | null),
        monthly_limit_points: normalizeOptionalLimit(editForm.monthly_limit_points as number | string | null),
        messages_dispatch_model_config: messagesDispatchFormStateToConfig({
          allow_messages_dispatch: editForm.allow_messages_dispatch,
          opus_mapped_model: editForm.opus_mapped_model,
          sonnet_mapped_model: editForm.sonnet_mapped_model,
          haiku_mapped_model: editForm.haiku_mapped_model,
          exact_model_mappings: editForm.exact_model_mappings,
        }),
      }
      // v-model.number 清空输入框时产生 ""，转为 null 让后端设为无限制
      const emptyToNull = (v: any) => (v === '' ? null : v)
      payload.daily_limit_points = emptyToNull(payload.daily_limit_points)
      payload.weekly_limit_points = emptyToNull(payload.weekly_limit_points)
      payload.monthly_limit_points = emptyToNull(payload.monthly_limit_points)
      payload.peak_rate_enabled = editForm.peak_rate_enabled
      payload.peak_start = editForm.peak_start
      payload.peak_end = editForm.peak_end
      payload.peak_rate_multiplier = normalizeRateMultiplier(editForm.peak_rate_multiplier)
      await adminAPI.groups.update(editingGroup.value.id, payload)
      appStore.showSuccess(t('admin.groups.groupUpdated'))
      closeEditModal()
      loadGroups()
    } catch (error: any) {
      appStore.showError(error.status === 409 && error.reason === 'MODEL_SETTINGS_CHANGED'
        ? (locale.value === 'zh' ? '模型展示列表已更新，请刷新分组后重试。' : 'The model list changed. Reload groups and try again.')
        : error.response?.data?.detail || t('admin.groups.failedToUpdate'))
    } finally {
      submitting.value = false
    }
  }

  const addCreateMessagesDispatchMapping = () => {
    createForm.exact_model_mappings.push({ claude_model: '', target_model: '' })
  }

  const removeCreateMessagesDispatchMapping = (row: MessagesDispatchMappingRow) => {
    const index = createForm.exact_model_mappings.indexOf(row)
    if (index !== -1) {
      createForm.exact_model_mappings.splice(index, 1)
    }
  }

  const addEditMessagesDispatchMapping = () => {
    editForm.exact_model_mappings.push({ claude_model: '', target_model: '' })
  }

  const removeEditMessagesDispatchMapping = (row: MessagesDispatchMappingRow) => {
    const index = editForm.exact_model_mappings.indexOf(row)
    if (index !== -1) {
      editForm.exact_model_mappings.splice(index, 1)
    }
  }

  const handleDynamicRates = (group: AdminGroup) => {
    dynamicRatesGroup.value = group
    showDynamicRatesModal.value = true
  }

  const handleRPMOverrides = (group: AdminGroup) => {
    rpmOverridesGroup.value = group
    showRPMOverridesModal.value = true
  }

  const handleDuplicate = async (group: AdminGroup) => {
    if (duplicatingGroupIds.has(group.id)) return

    duplicatingGroupIds.add(group.id)
    try {
      const duplicate = await adminAPI.groups.duplicate(group.id)
      appStore.showSuccess(t('admin.groups.duplicateSuccess', { name: duplicate.name }))
      await loadGroups()
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('admin.groups.duplicateFailed')))
    } finally {
      duplicatingGroupIds.delete(group.id)
    }
  }

  const saveGroupColor = async (id: string, color: string) => {
    if (savingColorIds.has(id)) return false
    savingColorIds.add(id)
    try {
      const updated = await adminAPI.groups.update(id, { color })
      const current = groups.value.find(group => group.id === id)
      if (current) {
        current.color = updated.color ?? color
        current.updated_at = updated.updated_at
      }
      appStore.showSuccess(t('admin.groups.colorUpdated'))
      return true
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('admin.groups.failedToUpdate')))
      return false
    } finally {
      savingColorIds.delete(id)
    }
  }

  const handleToggleStatus = async (group: AdminGroup) => {
    if (togglingStatusIds.has(group.id)) return
    const nextStatus: 'active' | 'inactive' = group.status === 'active' ? 'inactive' : 'active'
    togglingStatusIds.add(group.id)
    try {
      const updated = await adminAPI.groups.toggleStatus(group.id, nextStatus)
      group.status = updated.status
      group.updated_at = updated.updated_at
      appStore.showSuccess(t('admin.groups.statusUpdated'))
      if (filters.status) {
        await loadGroups()
      }
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('admin.groups.failedToUpdateStatus')))
    } finally {
      togglingStatusIds.delete(group.id)
    }
  }

  const handleDelete = (group: AdminGroup) => {
    deletingGroup.value = group
    showDeleteDialog.value = true
  }

  const confirmDelete = async () => {
    if (!deletingGroup.value) return

    try {
      await adminAPI.groups.delete(deletingGroup.value.id)
      appStore.showSuccess(t('admin.groups.groupDeleted'))
      showDeleteDialog.value = false
      deletingGroup.value = null
      loadGroups()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.groups.failedToDelete'))
      console.error('Error deleting group:', error)
    }
  }

  // 打开排序弹窗
  const openSortModal = async () => {
    try {
      // 获取所有分组（不分页）
      const allGroups = await adminAPI.groups.getAll()
      // 按 sort_order 排序
      sortableGroups.value = [...allGroups].sort((a, b) => a.sort_order - b.sort_order)
      showSortModal.value = true
    } catch (error) {
      appStore.showError(t('admin.groups.failedToLoad'))
      console.error('Error loading groups for sorting:', error)
    }
  }

  // 关闭排序弹窗
  const closeSortModal = () => {
    showSortModal.value = false
    sortableGroups.value = []
  }

  // 保存排序
  const saveSortOrder = async () => {
    sortSubmitting.value = true
    try {
      const updates = sortableGroups.value.map((g, index) => ({
        id: g.id,
        sort_order: index * 10,
      }))
      await adminAPI.groups.updateSortOrder(updates)
      appStore.showSuccess(t('admin.groups.sortOrderUpdated'))
      closeSortModal()
      void fetchGroups(true)
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.groups.failedToUpdateSortOrder'))
      console.error('Error updating sort order:', error)
    } finally {
      sortSubmitting.value = false
    }
  }

  onMounted(() => {
    loadGroups()
    void loadLiveCapability()
    loadModelsListCandidates('create', null, createForm.platform)
  })

  onUnmounted(() => {
    clearTimeout(searchTimeout)
  })

  const $ = ui.bindings({
    loadGroups,
    loading,
    t,
    toggleableColumns,
    toggleColumn,
    isColumnVisible,
    openSortModal,
    openCreateModal,
    handleSearch,
    searchQuery,
    statusOptions,
    handleFilterChange,
    filters,
    exclusiveOptions,
    columns,
    groups,
    sorting,
    handleSort,
    isUsageSummaryPending,
    getQuotaUsageClass,
    usageMap,
    groupLimitPoints,
    formatPoints,
    formatDateValue,
    capacityMap,
    handleEdit,
    duplicatingGroupIds,
    handleDuplicate,
    togglingStatusIds,
    savingColorIds,
    saveGroupColor,
    handleToggleStatus,
    handleDynamicRates,
    handleRPMOverrides,
    handleDelete,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    showCreateModal,
    closeCreateModal,
    submitting,
    handleCreateGroup,
    createForm,
    copyAccountsGroupOptions,
    createModelsListState,
    createModelsListSelectedCount,
    selectAllModelsListItems,
    invertModelsListSelection,
    createModelsListLoading,
    moveCreateModelsListItem,
    toggleLive,
    addCreateMessagesDispatchMapping,
    getCreateMessagesDispatchRowKey,
    removeCreateMessagesDispatchMapping,
    showEditModal,
    closeEditModal,
    handleUpdateGroup,
    editForm,
    copyAccountsGroupOptionsForEdit,
    editStatusOptions,
    editModelsListState,
    editModelsListSelectedCount,
    editModelsListLoading,
    moveEditModelsListItem,
    editingGroup,
    addEditMessagesDispatchMapping,
    getEditMessagesDispatchRowKey,
    removeEditMessagesDispatchMapping,
    showDeleteDialog,
    deleteConfirmMessage,
    confirmDelete,
    showUnsupportedLiveConfirm,
    confirmUnsupportedLive,
    cancelUnsupportedLive,
    showSortModal,
    closeSortModal,
    sortSubmitting,
    saveSortOrder,
    sortableGroups,
    showDynamicRatesModal,
    dynamicRatesGroup,
    showRPMOverridesModal,
    rpmOverridesGroup,
  })
  return () => (
    <AppLayout data-s-cf547b76d="">
      <div data-s-cf547b76d="" className="groups-view page-shell--wide">
        <AdminPageLayout
          {...ui.props({
            'data-s-cf547b76d': '',
            slots: {
              actions: () => (
                <>
                  <Tooltip>
                    <TooltipTrigger
                      render={
                        <LiquidButton
                          type="button"
                          variant="outline"
                          size="icon"
                          onClick={$.loadGroups}
                          disabled={$.loading}
                          aria-label={$.t('common.refresh')}
                        />
                      }
                    >
                      <Icon
                        name="refresh"
                        size="sm"
                        className={$.loading ? 'animate-spin' : ''}
                      />
                    </TooltipTrigger>
                    <TooltipContent>{$.t('common.refresh')}</TooltipContent>
                  </Tooltip>

                  <DropdownMenu>
                    <DropdownMenuTrigger
                      render={
                        <LiquidButton
                          type="button"
                          variant="outline"
                          aria-label={$.t('admin.groups.columnSettings')}
                        />
                      }
                    >
                      <Icon name="grid" size="sm" />
                      <span className="hidden sm:inline">{$.t('admin.groups.columnSettings')}</span>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">
                      {$.toggleableColumns.map((col) => (
                        <DropdownMenuCheckboxItem
                          key={col.key}
                          closeOnClick={false}
                          checked={$.isColumnVisible(col.key)}
                          onCheckedChange={() => $.toggleColumn(col.key)}
                        >
                          {col.label}
                        </DropdownMenuCheckboxItem>
                      ))}
                    </DropdownMenuContent>
                  </DropdownMenu>

                  <LiquidButton
                    type="button"
                    variant="outline"
                    onClick={$.openSortModal}
                    title={$.t('admin.groups.sortOrder')}
                  >
                    <Icon name="arrowsUpDown" size="sm" />
                    <span>{$.t('admin.groups.sortOrder')}</span>
                  </LiquidButton>

                  <LiquidButton
                    type="button"
                    onClick={$.openCreateModal}
                    data-tour="groups-create-btn"
                  >
                    <Icon name="plus" size="sm" />
                    <span>{$.t('admin.groups.createGroup')}</span>
                  </LiquidButton>
                </>
              ),
              filters: () => (
                <div data-s-cf547b76d="" className="groups-view__filters">
                  <InputGroup className="groups-view__search">
                    <InputGroupAddon align="inline-start">
                      <Icon name="search" size="sm" className="text-muted-foreground" />
                    </InputGroupAddon>
                    <InputGroupInput
                      type="search"
                      aria-label={$.t('admin.groups.searchGroups')}
                      placeholder={$.t('admin.groups.searchGroups')}
                      value={$.searchQuery}
                      onChange={(event) => {
                        $.searchQuery = event.currentTarget.value
                        $.handleSearch()
                      }}
                    />
                  </InputGroup>
                  <Select searchable={false}
                    className="groups-view__select"
                    ariaLabel={$.t('admin.groups.allStatus')}
                    options={$.statusOptions}
                    modelValue={$.filters.status}
                    onUpdateModelValue={(next: string) => {
                      $.filters.status = next
                      $.handleFilterChange()
                    }}
                  />
                  <Select searchable={false}
                    className="groups-view__select"
                    ariaLabel={$.t('admin.groups.allGroups')}
                    options={$.exclusiveOptions}
                    modelValue={$.filters.is_exclusive}
                    onUpdateModelValue={(next: string) => {
                      $.filters.is_exclusive = next
                      $.handleFilterChange()
                    }}
                  />
                </div>
              ),
              default: () => (
                <DataTable
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    columns: $.columns,
                    data: $.groups,
                    sorting: $.sorting,
                    loading: $.loading,
                    serverSideSort: true,
                    defaultSortKey: 'sort_order',
                    defaultSortOrder: 'asc',
                    onSort: $.handleSort,
                    slots: {
                      'cell-name': ({ value, row }: any) => (
                        <div className="groups-view__name-cell">
                          <div className="groups-view__name-row">
                            <span className="groups-view__name" title={value}>
                              {ui.text(value)}
                            </span>
                            {row.is_exclusive ? (
                              <Tooltip>
                                <TooltipTrigger
                                  render={
                                    <span className="inline-flex shrink-0 items-center text-muted-foreground" />
                                  }
                                >
                                  <Icon name="lock" size="xs" className="size-3.5" />
                                </TooltipTrigger>
                                <TooltipContent>{$.t('admin.groups.exclusive')}</TooltipContent>
                              </Tooltip>
                            ) : null}
                          </div>
                          {row.description ? (
                            <p className="groups-view__desc" title={row.description}>
                              {ui.text(row.description)}
                            </p>
                          ) : null}
                        </div>
                      ),
                      'cell-color': ({ row }: { row: AdminGroup }) => (
                        <GroupColorPicker key={row.id} name={row.name} value={groupColor(row)}
                          saving={$.savingColorIds.has(row.id)} onSave={color => $.saveGroupColor(row.id, color)} />
                      ),
                      'cell-id': ({ value }: any) => (
                        <span className="font-mono text-xs text-muted-foreground">
                          {'#'}
                          {ui.text(value)}
                        </span>
                      ),
                      'cell-rate_multiplier': ({ value }: any) => (
                        <span className="font-medium tabular-nums text-foreground">
                          {ui.text(value)}
                          {'x'}
                        </span>
                      ),
                      'cell-is_exclusive': ({ value }: any) => (
                        <Badge size="sm" variant={value ? 'info' : 'secondary'}>
                          {ui.text(value ? $.t('admin.groups.exclusive') : $.t('admin.groups.public'))}
                        </Badge>
                      ),
                      'cell-status': ({ value }: any) => (
                        <Badge
                          size="sm"
                          dot
                          variant={value === 'active' ? 'success' : 'destructive'}
                        >
                          {ui.text($.t('admin.accounts.status.' + value))}
                        </Badge>
                      ),
                      'cell-account_count': ({ row }: any) => {
                        const activeCount = row.active_account_count || 0
                        const limitedCount = row.rate_limited_account_count || 0
                        const totalCount = row.account_count || 0
                        return (
                          <div className="groups-view__accounts">
                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <span className="inline-flex items-center gap-1 text-xs font-medium tabular-nums text-success" />
                                }
                              >
                                <Icon name="checkCircle" size="xs" className="size-3.5 shrink-0" />
                                <span>{ui.text(activeCount)}</span>
                              </TooltipTrigger>
                              <TooltipContent>
                                {`${$.t('admin.groups.accountsAvailableLabel')}: ${activeCount}`}
                              </TooltipContent>
                            </Tooltip>
                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <span
                                    className={`inline-flex items-center gap-1 text-xs font-medium tabular-nums ${
                                      limitedCount > 0 ? 'text-warning' : 'text-muted-foreground/70'
                                    }`}
                                  />
                                }
                              >
                                <Icon name="exclamationTriangle" size="xs" className="size-3.5 shrink-0" />
                                <span>{ui.text(limitedCount)}</span>
                              </TooltipTrigger>
                              <TooltipContent>
                                {`${$.t('admin.groups.accountsRateLimitedLabel')}: ${limitedCount}`}
                              </TooltipContent>
                            </Tooltip>
                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <span className="inline-flex items-center gap-1 text-xs font-medium tabular-nums text-foreground" />
                                }
                              >
                                <Icon name="users" size="xs" className="size-3.5 shrink-0 text-muted-foreground" />
                                <span>{ui.text(totalCount)}</span>
                              </TooltipTrigger>
                              <TooltipContent>
                                {`${$.t('admin.groups.accountsTotalLabel')}: ${totalCount}`}
                              </TooltipContent>
                            </Tooltip>
                          </div>
                        )
                      },
                      'cell-capacity': ({ row }: any) =>
                        $.capacityMap.get(row.id) ? (
                          <GroupCapacityBadge
                            {...ui.props({
                              'data-s-cf547b76d': '',
                              concurrencyUsed: $.capacityMap.get(row.id)!.concurrencyUsed,
                              concurrencyMax: $.capacityMap.get(row.id)!.concurrencyMax,
                              sessionsUsed: $.capacityMap.get(row.id)!.sessionsUsed,
                              sessionsMax: $.capacityMap.get(row.id)!.sessionsMax,
                              rpmUsed: $.capacityMap.get(row.id)!.rpmUsed,
                              rpmMax: $.capacityMap.get(row.id)!.rpmMax,
                            })}
                          />
                        ) : (
                          <span className="text-xs text-muted-foreground">{'—'}</span>
                        ),
                      'cell-usage': ({ row }: any) => {
                        if ($.isUsageSummaryPending(row.id)) {
                          return <span className="text-xs text-muted-foreground">{'—'}</span>
                        }
                        const todayText = $.formatPoints($.usageMap.get(row.id)?.today_cost ?? 0)
                        const yesterdayText = $.formatPoints($.usageMap.get(row.id)?.yesterday_cost ?? 0)
                        const totalText = $.formatPoints($.usageMap.get(row.id)?.total_cost ?? 0)
                        return (
                          <Tooltip>
                            <TooltipTrigger
                              render={<div className="groups-view__usage" />}
                            >
                              <span className="groups-view__usage-label">
                                {ui.text($.t('admin.groups.usageToday'))}
                              </span>
                              <span className="groups-view__usage-value">
                                {ui.text(todayText)}
                              </span>
                              <span className="groups-view__usage-label">
                                {ui.text($.t('admin.groups.usageTotal'))}
                              </span>
                              <span className="groups-view__usage-value">
                                {ui.text(totalText)}
                              </span>
                            </TooltipTrigger>
                            <TooltipContent>
                              <div className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 tabular-nums">
                                <span className="opacity-75">{$.t('admin.groups.usageToday')}</span>
                                <span className="text-right font-medium">{todayText}</span>
                                <span className="opacity-75">{$.t('admin.groups.usageYesterday')}</span>
                                <span className="text-right font-medium">{yesterdayText}</span>
                                <span className="opacity-75">{$.t('admin.groups.usageTotal')}</span>
                                <span className="text-right font-medium">{totalText}</span>
                              </div>
                            </TooltipContent>
                          </Tooltip>
                        )
                      },
                      'cell-updated_at': ({ value }: any) => (
                        <span className="text-xs tabular-nums text-muted-foreground">
                          {value ? ui.text($.formatDateValue(value, 'YYYY-MM-DD HH:mm:ss')) : '—'}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => {
                        const isActive = row.status === 'active'
                        const isDuplicating = $.duplicatingGroupIds.has(row.id)
                        const isToggling = $.togglingStatusIds.has(row.id)
                        const toggleLabel = isActive
                          ? $.t('admin.groups.disableGroup')
                          : $.t('admin.groups.enableGroup')
                        const duplicateLabel = isDuplicating
                          ? $.t('admin.groups.duplicating')
                          : $.t('admin.groups.duplicate')
                        return (
                          <div className="groups-view__actions">
                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <LiquidButton
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={$.t('common.edit')}
                                    disabled={$.savingColorIds.has(row.id)}
                                    onClick={() => $.handleEdit(row)}
                                    className="text-muted-foreground hover:text-primary"
                                  />
                                }
                              >
                                <Icon name="edit" size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{$.t('common.edit')}</TooltipContent>
                            </Tooltip>

                            {row.platform === 'openai' && <Tooltip>
                              <TooltipTrigger render={
                                <RouterLink
                                  to={{ path: gatewayPaths.models, query: { group: row.id } }}
                                  aria-label={$.t('nav.gatewayModels')}
                                  className={buttonVariants({ variant: 'ghost', size: 'icon-sm' })}
                                />
                              }>
                                <Icon name="link" size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{$.t('nav.gatewayModels')}</TooltipContent>
                            </Tooltip>}

                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <LiquidButton
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={toggleLabel}
                                    disabled={isToggling}
                                    onClick={() => $.handleToggleStatus(row)}
                                    className={
                                      isActive
                                        ? 'text-warning hover:text-warning'
                                        : 'text-success hover:text-success'
                                    }
                                  />
                                }
                              >
                                <Icon name="power" size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{toggleLabel}</TooltipContent>
                            </Tooltip>

                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <LiquidButton
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    data-testid="group-duplicate"
                                    aria-label={duplicateLabel}
                                    disabled={isDuplicating}
                                    onClick={() => $.handleDuplicate(row)}
                                    className="text-muted-foreground hover:text-foreground"
                                  />
                                }
                              >
                                <Icon name="copy" size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{duplicateLabel}</TooltipContent>
                            </Tooltip>

                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <LiquidButton
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={$.t('admin.groups.dynamicRates.action')}
                                    onClick={() => $.handleDynamicRates(row)}
                                    className="text-muted-foreground hover:text-foreground"
                                  />
                                }
                              >
                                <Icon name="chart" size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{$.t('admin.groups.dynamicRates.action')}</TooltipContent>
                            </Tooltip>

                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <LiquidButton
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={$.t('admin.groups.rpmOverrides')}
                                    onClick={() => $.handleRPMOverrides(row)}
                                    className="text-muted-foreground hover:text-foreground"
                                  />
                                }
                              >
                                <Icon name="bolt" size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{$.t('admin.groups.rpmOverrides')}</TooltipContent>
                            </Tooltip>

                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <LiquidButton
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={$.t('common.delete')}
                                    onClick={() => $.handleDelete(row)}
                                    className="text-muted-foreground hover:text-destructive"
                                  />
                                }
                              >
                                <Icon name="trash" size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{$.t('common.delete')}</TooltipContent>
                            </Tooltip>
                          </div>
                        )
                      },
                      empty: () => (
                        <EmptyState
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            title: $.t('admin.groups.noGroupsYet'),
                            description: $.t('admin.groups.createFirstGroup'),
                            actionText: $.t('admin.groups.createGroup'),
                            onAction: $.openCreateModal,
                          })}
                        />
                      ),
                    },
                  })}
                />
              ),
              pagination: () => (
                <Pagination
                  {...ui.props({
                    'data-s-cf547b76d': '',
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
      </div>
      {
        <BaseDialog
          {...ui.props({
            'data-s-cf547b76d': '',
            show: $.showCreateModal,
            title: $.t('admin.groups.createGroup'),
            width: 'normal',
            onClose: $.closeCreateModal,
            slots: {
              footer: () => (
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-78">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        variant: 'outline',
                        onClick: $.closeCreateModal,
                        type: 'button',
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'create-group-form',
                        disabled: $.submitting,
                        className: '',
                        'data-tour': 'group-form-submit',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            loading: $.submitting,
                            loadingText: $.t('admin.groups.creating'),
                          })}
                        >
                          {ui.text($.t('common.create'))}
                        </LoadingButtonContent>
                      }
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <form
              {...ui.dom({
                'data-s-cf547b76d': '',
                id: 'create-group-form',
                onSubmit: ui.event(['prevent'], $.handleCreateGroup),
                className: 'views-admin-groups-view__form',
              })}
            >
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.name'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-cf547b76d': '',
                          type: 'text',
                          required: true,
                          className: 'input',
                          placeholder: $.t('admin.groups.enterGroupName'),
                          'data-tour': 'group-form-name',
                        },
                        ui.control(
                          'input',
                          'text',
                          $.createForm.name,
                          ($next: any) => {
                            $.createForm.name = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              <GroupColorField label={$.t('admin.groups.form.color')} value={$.createForm.color}
                onChange={color => { $.createForm.color = color }} />
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.description'))}
                    </label>
                  }
                  {
                    <LiquidTextarea
                      {...ui.dom(
                        {
                          'data-s-cf547b76d': '',
                          rows: '3',
                          className: 'input',
                          placeholder: $.t('admin.groups.optionalDescription'),
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.createForm.description,
                          ($next: any) => {
                            $.createForm.description = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              {
                <GroupTranslationsFields
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    modelValue: $.createForm.i18n,
                    onUpdateModelValue: ($next: any) => {
                      $.createForm.i18n = $next
                    },
                  })}
                />
              }
              {$.copyAccountsGroupOptions.length > 0 ? (
                <div data-s-cf547b76d="">
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-15">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label">
                          {ui.text($.t('admin.groups.copyAccounts.title'))}
                        </label>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-16">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                name: 'questionCircle',
                                size: 'sm',
                                strokeWidth: 2,
                                className: 'views-admin-groups-view__icon-4',
                              })}
                            />
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-17">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-18">
                                  {
                                    <p data-s-cf547b76d="" className="views-admin-groups-view__description">
                                      {ui.text($.t('admin.groups.copyAccounts.tooltip'))}
                                    </p>
                                  }
                                  {<div data-s-cf547b76d="" className="views-admin-groups-view__panel-19" />}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {$.createForm.copy_accounts_from_group_ids.length > 0 ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-20">
                      {ui.list($.createForm.copy_accounts_from_group_ids, (groupId) => (
                        <span key={groupId} data-s-cf547b76d="" className="views-admin-groups-view__text-17">
                          {ui.text(
                            $.copyAccountsGroupOptions.find((o) => o.value === groupId)?.label ||
                              `#${groupId}`,
                          )}{' '}
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.createForm.copy_accounts_from_group_ids =
                                    $.createForm.copy_accounts_from_group_ids.filter((id) => id !== groupId)
                                },
                                className: 'views-admin-groups-view__action-8',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'x', size: 'xs' })} />}
                            </LiquidButton>
                          }
                        </span>
                      ))}
                    </div>
                  ) : null}
                  {
                    <Select
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        modelValue: null,
                        options: [
                          {
                            value: null,
                            label: $.t('admin.groups.copyAccounts.selectPlaceholder'),
                          },
                          ...$.copyAccountsGroupOptions.map((opt) => ({
                            ...opt,
                            disabled: $.createForm.copy_accounts_from_group_ids.includes(opt.value),
                          })),
                        ],
                        onChange: (value: any) => {
                          const val = String(value ?? '')
                          if (val && !$.createForm.copy_accounts_from_group_ids.includes(val)) {
                            $.createForm.copy_accounts_from_group_ids.push(val)
                          }
                        },
                      })}
                    />
                  }
                  {
                    <p data-s-cf547b76d="" className="input-hint">
                      {ui.text($.t('admin.groups.copyAccounts.hint'))}
                    </p>
                  }
                </div>
              ) : null}
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.rateMultiplier'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-cf547b76d': '',
                          type: 'number',
                          step: '0.001',
                          min: '0.001',
                          required: true,
                          className: 'input',
                          'data-tour': 'group-form-multiplier',
                        },
                        ui.control(
                          'input',
                          'number',
                          $.createForm.rate_multiplier,
                          ($next: any) => {
                            $.createForm.rate_multiplier = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p data-s-cf547b76d="" className="input-hint">
                      {ui.text($.t('admin.groups.rateMultiplierHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.rpmLimit'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-cf547b76d': '',
                          type: 'number',
                          min: '0',
                          step: '1',
                          className: 'input',
                          placeholder: $.t('admin.groups.form.rpmLimitPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'number',
                          $.createForm.rpm_limit,
                          ($next: any) => {
                            $.createForm.rpm_limit = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p data-s-cf547b76d="" className="input-hint">
                      {ui.text($.t('admin.groups.form.rpmLimitHint'))}
                    </p>
                  }
                </div>
              }
              {
                <OpenAIFastPolicyFields
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    idPrefix: 'create-group-fast',
                    ultrafast: $.createForm.force_openai_ultrafast,
                    onUpdateUltrafast: ($next: any) => {
                      $.createForm.force_openai_ultrafast = $next
                    },
                    force: $.createForm.force_openai_fast,
                    onUpdateForce: ($next: any) => {
                      $.createForm.force_openai_fast = $next
                    },
                    free: $.createForm.free_openai_fast,
                    onUpdateFree: ($next: any) => {
                      $.createForm.free_openai_fast = $next
                    },
                  })}
                />
              }
                <div data-s-cf547b76d="" data-tour="group-form-exclusive">
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-15">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label">
                          {ui.text($.t('admin.groups.form.exclusive'))}
                        </label>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-16">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                name: 'questionCircle',
                                size: 'sm',
                                strokeWidth: 2,
                                className: 'views-admin-groups-view__icon-4',
                              })}
                            />
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-17">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-18">
                                  {
                                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-2">
                                      {ui.text($.t('admin.groups.exclusiveTooltip.title'))}
                                    </p>
                                  }
                                  {
                                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-3">
                                      {ui.text($.t('admin.groups.exclusiveTooltip.description'))}
                                    </p>
                                  }
                                  {
                                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-21">
                                      {
                                        <p
                                          data-s-cf547b76d=""
                                          className="views-admin-groups-view__description"
                                        >
                                          {
                                            <span
                                              data-s-cf547b76d=""
                                              className="views-admin-groups-view__text-18"
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-cf547b76d': '',
                                                    name: 'lightbulb',
                                                    size: 'xs',
                                                  })}
                                                />
                                              }{' '}
                                              {ui.text($.t('admin.groups.exclusiveTooltip.example'))}
                                            </span>
                                          }{' '}
                                          {ui.text($.t('admin.groups.exclusiveTooltip.exampleContent'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {<div data-s-cf547b76d="" className="views-admin-groups-view__panel-19" />}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-22">
                      <LiquidSwitch
                        checked={$.createForm.is_exclusive}
                        aria-label={$.t('admin.groups.form.exclusive')}
                        onCheckedChange={(checked) => {
                          $.createForm.is_exclusive = checked
                        }}
                      />
                      {
                        <span data-s-cf547b76d="" className="views-admin-groups-view__text-19">
                          {ui.text(
                            $.createForm.is_exclusive
                              ? $.t('admin.groups.exclusive')
                              : $.t('admin.groups.public'),
                          )}
                        </span>
                      }
                    </div>
                  }
                </div>
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-25">
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-26">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="views-admin-groups-view__label">
                              {ui.text(
                                $.t('admin.groups.modelsList.title', {
                                  endpoint: '/v1/models',
                                }),
                              )}
                            </label>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-4">
                              {ui.text(
                                $.t('admin.groups.modelsList.hint', {
                                  endpoint: '/v1/models',
                                }),
                              )}
                            </p>
                          }
                        </div>
                      }
                      <LiquidSwitch
                        checked={$.createModelsListState.enabled}
                        aria-label={$.t('admin.groups.modelsList.title', { endpoint: '/v1/models' })}
                        onCheckedChange={(checked) => {
                          $.createModelsListState.enabled = checked
                        }}
                      />
                    </div>
                  }
                  {$.createModelsListState.enabled ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-27">
                      {!$.createModelsListLoading && $.createModelsListState.items.length > 0 ? (
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-28">
                          {
                            <span data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                              {ui.text(
                                $.t('admin.groups.modelsList.selectedSummary', {
                                  selected: $.createModelsListSelectedCount,
                                  total: $.createModelsListState.items.length,
                                }),
                              )}
                            </span>
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-29">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'views-admin-groups-view__action-9',
                                    onClick: () => {
                                      $.selectAllModelsListItems($.createModelsListState)
                                    },
                                  })}
                                >
                                  {ui.text($.t('admin.groups.modelsList.selectAll'))}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'views-admin-groups-view__action-10',
                                    onClick: () => {
                                      $.invertModelsListSelection($.createModelsListState)
                                    },
                                  })}
                                >
                                  {ui.text($.t('admin.groups.modelsList.invertSelection'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      ) : null}
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-30">
                          {$.createModelsListLoading ? (
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-5">
                              {ui.text($.t('admin.groups.modelsList.loading'))}
                            </p>
                          ) : $.createModelsListState.items.length === 0 ? (
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-5">
                              {ui.text($.t('admin.groups.modelsList.empty'))}
                            </p>
                          ) : null}
                          {ui.list($.createModelsListState.items, (item, index) => (
                            <div
                              key={item.id}
                              data-s-cf547b76d=""
                              className="views-admin-groups-view__panel-31"
                            >
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    {
                                      'data-s-cf547b76d': '',
                                      type: 'checkbox',
                                      className: 'views-admin-groups-view__field-4',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      item.selected,
                                      ($next: any) => {
                                        item.selected = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-20">
                                  {ui.text(item.id)}
                                </span>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    disabled: index === 0,
                                    className: 'views-admin-groups-view__action-11',
                                    onClick: () => {
                                      $.moveCreateModelsListItem(index, index - 1)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-cf547b76d': '', name: 'arrowUp', size: 'sm' })}
                                    />
                                  }
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    disabled: index === $.createModelsListState.items.length - 1,
                                    className: 'views-admin-groups-view__action-11',
                                    onClick: () => {
                                      $.moveCreateModelsListItem(index, index + 1)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-cf547b76d': '', name: 'arrowDown', size: 'sm' })}
                                    />
                                  }
                                </LiquidButton>
                              }
                            </div>
                          ))}
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
              <div data-s-cf547b76d="" className="group-form__section">
                <div className="flex items-center justify-between gap-3">
                  <span>{ui.text($.t('admin.groups.allowImageGeneration'))}</span>
                  <LiquidSwitch
                    checked={$.createForm.allow_image_generation}
                    aria-label={$.t('admin.groups.allowImageGeneration')}
                    onCheckedChange={(checked) => {
                      $.createForm.allow_image_generation = checked
                    }}
                  />
                </div>
              </div>
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-47">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.openaiLive.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                          {ui.text($.t('admin.groups.openaiLive.allow'))}
                        </label>
                      }
                      <LiquidSwitch
                        checked={$.createForm.allow_live}
                        aria-label={$.t('admin.groups.openaiLive.allow')}
                        onCheckedChange={() => {
                          void $.toggleLive('create')
                        }}
                      />
                    </div>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-11">
                      {ui.text($.t('admin.groups.openaiLive.hint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-47">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.ccsCodexWebsocket.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                          {ui.text($.t('admin.groups.ccsCodexWebsocket.allow'))}
                        </label>
                      }
                      <LiquidSwitch
                        checked={$.createForm.ccs_codex_ws_enabled}
                        aria-label={$.t('admin.groups.ccsCodexWebsocket.allow')}
                        onCheckedChange={(checked) => {
                          $.createForm.ccs_codex_ws_enabled = checked
                        }}
                      />
                    </div>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-11">
                      {ui.text($.t('admin.groups.ccsCodexWebsocket.hint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-47">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.openaiMessages.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                          {ui.text($.t('admin.groups.openaiMessages.allowDispatch'))}
                        </label>
                      }
                      <LiquidSwitch
                        checked={$.createForm.allow_messages_dispatch}
                        aria-label={$.t('admin.groups.openaiMessages.allowDispatch')}
                        onCheckedChange={(checked) => {
                          $.createForm.allow_messages_dispatch = checked
                        }}
                      />
                    </div>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-11">
                      {ui.text($.t('admin.groups.openaiMessages.allowDispatchHint'))}
                    </p>
                  }
                  {$.createForm.allow_messages_dispatch ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-46">
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-54">
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-55">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-56">
                                  {<div data-s-cf547b76d="" className="views-admin-groups-view__panel-57" />}
                                  {
                                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-9">
                                      {ui.text($.t('admin.groups.openaiMessages.familyMappingTitle'))}
                                    </label>
                                  }
                                </div>
                              }
                              {
                                <p data-s-cf547b76d="" className="views-admin-groups-view__description-4">
                                  {ui.text($.t('admin.groups.openaiMessages.familyMappingHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-58">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-59">
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <label data-s-cf547b76d="" className="input-label">
                                          {ui.text($.t('admin.groups.openaiMessages.opusModel'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-cf547b76d': '',
                                              type: 'text',
                                              placeholder: $.t(
                                                'admin.groups.openaiMessages.opusModelPlaceholder',
                                              ),
                                              className: 'input',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.createForm.opus_mapped_model,
                                              ($next: any) => {
                                                $.createForm.opus_mapped_model = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <label data-s-cf547b76d="" className="input-label">
                                          {ui.text($.t('admin.groups.openaiMessages.sonnetModel'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-cf547b76d': '',
                                              type: 'text',
                                              placeholder: $.t(
                                                'admin.groups.openaiMessages.sonnetModelPlaceholder',
                                              ),
                                              className: 'input',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.createForm.sonnet_mapped_model,
                                              ($next: any) => {
                                                $.createForm.sonnet_mapped_model = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <label data-s-cf547b76d="" className="input-label">
                                          {ui.text($.t('admin.groups.openaiMessages.haikuModel'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-cf547b76d': '',
                                              type: 'text',
                                              placeholder: $.t(
                                                'admin.groups.openaiMessages.haikuModelPlaceholder',
                                              ),
                                              className: 'input',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.createForm.haiku_mapped_model,
                                              ($next: any) => {
                                                $.createForm.haiku_mapped_model = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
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
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-60">
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-61">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-62">
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <div
                                          data-s-cf547b76d=""
                                          className="views-admin-groups-view__panel-56"
                                        >
                                          {
                                            <div
                                              data-s-cf547b76d=""
                                              className="views-admin-groups-view__panel-63"
                                            />
                                          }
                                          {
                                            <label
                                              data-s-cf547b76d=""
                                              className="views-admin-groups-view__label-10"
                                            >
                                              {ui.text($.t('admin.groups.openaiMessages.exactMappingTitle'))}
                                            </label>
                                          }
                                        </div>
                                      }
                                      {
                                        <p
                                          data-s-cf547b76d=""
                                          className="views-admin-groups-view__description-12"
                                        >
                                          {ui.text($.t('admin.groups.openaiMessages.exactMappingHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-64">
                              {$.createForm.exact_model_mappings.length === 0 ? (
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-65">
                                  {
                                    <span data-s-cf547b76d="">
                                      {ui.text($.t('admin.groups.openaiMessages.noExactMappings'))}
                                    </span>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-cf547b76d': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: $.addCreateMessagesDispatchMapping,
                                        className: 'views-admin-groups-view__action-13',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-cf547b76d': '', name: 'plus', size: 'sm' })}
                                        />
                                      }{' '}
                                      {ui.text($.t('admin.groups.openaiMessages.addExactMapping'))}
                                    </LiquidButton>
                                  }
                                </div>
                              ) : (
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-66">
                                  {ui.list($.createForm.exact_model_mappings, (row) => (
                                    <div
                                      key={$.getCreateMessagesDispatchRowKey(row)}
                                      data-s-cf547b76d=""
                                      className="views-admin-groups-view__panel-67"
                                    >
                                      {
                                        <div
                                          data-s-cf547b76d=""
                                          className="views-admin-groups-view__panel-68"
                                        >
                                          {
                                            <div
                                              data-s-cf547b76d=""
                                              className="views-admin-groups-view__panel-69"
                                            >
                                              {
                                                <div data-s-cf547b76d="">
                                                  {
                                                    <label data-s-cf547b76d="" className="input-label">
                                                      {ui.text(
                                                        $.t('admin.groups.openaiMessages.claudeModel'),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-cf547b76d': '',
                                                          type: 'text',
                                                          placeholder: $.t(
                                                            'admin.groups.openaiMessages.claudeModelPlaceholder',
                                                          ),
                                                          className: 'views-admin-groups-view__field-8 input',
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'text',
                                                          row.claude_model,
                                                          ($next: any) => {
                                                            row.claude_model = $next
                                                          },
                                                          [],
                                                          undefined,
                                                        ),
                                                      )}
                                                    />
                                                  }
                                                </div>
                                              }
                                              {
                                                <div
                                                  data-s-cf547b76d=""
                                                  className="views-admin-groups-view__panel-70"
                                                >
                                                  {
                                                    <Icon
                                                      {...ui.props({
                                                        'data-s-cf547b76d': '',
                                                        name: 'arrowRight',
                                                        size: 'sm',
                                                        className: 'views-admin-groups-view__icon-6',
                                                      })}
                                                    />
                                                  }
                                                </div>
                                              }
                                              {
                                                <div data-s-cf547b76d="">
                                                  {
                                                    <label data-s-cf547b76d="" className="input-label">
                                                      {ui.text(
                                                        $.t('admin.groups.openaiMessages.targetModel'),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-cf547b76d': '',
                                                          type: 'text',
                                                          placeholder: $.t(
                                                            'admin.groups.openaiMessages.targetModelPlaceholder',
                                                          ),
                                                          className: 'views-admin-groups-view__field-8 input',
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'text',
                                                          row.target_model,
                                                          ($next: any) => {
                                                            row.target_model = $next
                                                          },
                                                          [],
                                                          undefined,
                                                        ),
                                                      )}
                                                    />
                                                  }
                                                </div>
                                              }
                                            </div>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-cf547b76d': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                onClick: () => {
                                                  $.removeCreateMessagesDispatchMapping(row)
                                                },
                                                className: 'views-admin-groups-view__action-14',
                                                title: $.t('admin.groups.openaiMessages.removeExactMapping'),
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-cf547b76d': '',
                                                    name: 'trash',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </LiquidButton>
                                          }
                                        </div>
                                      }
                                    </div>
                                  ))}
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-cf547b76d': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: $.addCreateMessagesDispatchMapping,
                                        className: 'views-admin-groups-view__action-15',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-cf547b76d': '', name: 'plus', size: 'sm' })}
                                        />
                                      }{' '}
                                      {ui.text($.t('admin.groups.openaiMessages.addExactMapping'))}
                                    </LiquidButton>
                                  }
                                </div>
                              )}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
            </form>
          }
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-cf547b76d': '',
            show: $.showEditModal,
            title: $.t('admin.groups.editGroup'),
            width: 'extra-wide',
            onClose: $.closeEditModal,
            slots: {
              footer: () => (
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-78">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        variant: 'outline',
                        onClick: $.closeEditModal,
                        type: 'button',
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'edit-group-form',
                        disabled: $.submitting,
                        className: '',
                        'data-tour': 'group-form-submit',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            loading: $.submitting,
                            loadingText: $.t('admin.groups.updating'),
                          })}
                        >
                          {ui.text($.t('common.update'))}
                        </LoadingButtonContent>
                      }
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {$.editingGroup ? (
            <form
              {...ui.dom({
                'data-s-cf547b76d': '',
                id: 'edit-group-form',
                onSubmit: ui.event(['prevent'], $.handleUpdateGroup),
                className: 'group-form',
              })}
            >
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.name'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-cf547b76d': '',
                          type: 'text',
                          required: true,
                          className: 'input',
                          'data-tour': 'edit-group-form-name',
                        },
                        ui.control(
                          'input',
                          'text',
                          $.editForm.name,
                          ($next: any) => {
                            $.editForm.name = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              <GroupColorField label={$.t('admin.groups.form.color')} value={$.editForm.color}
                onChange={color => { $.editForm.color = color }} />
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.description'))}
                    </label>
                  }
                  {
                    <LiquidTextarea
                      {...ui.dom(
                        { 'data-s-cf547b76d': '', rows: '3', className: 'input' },
                        ui.control(
                          'textarea',
                          '',
                          $.editForm.description,
                          ($next: any) => {
                            $.editForm.description = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              {
                <GroupTranslationsFields
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    modelValue: $.editForm.i18n,
                    onUpdateModelValue: ($next: any) => {
                      $.editForm.i18n = $next
                    },
                  })}
                />
              }
              {$.copyAccountsGroupOptionsForEdit.length > 0 ? (
                <div data-s-cf547b76d="">
                  {
                    <div data-s-cf547b76d="" className="group-form__label-row">
                      {
                        <label data-s-cf547b76d="" className="input-label">
                          {ui.text($.t('admin.groups.copyAccounts.title'))}
                        </label>
                      }
                      {
                        <HelpTooltip
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            content: $.t('admin.groups.copyAccounts.tooltipEdit'),
                          })}
                        />
                      }
                    </div>
                  }
                  {$.editForm.copy_accounts_from_group_ids.length > 0 ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-20">
                      {ui.list($.editForm.copy_accounts_from_group_ids, (groupId) => (
                        <span key={groupId} data-s-cf547b76d="" className="views-admin-groups-view__text-17">
                          {ui.text(
                            $.copyAccountsGroupOptionsForEdit.find((o) => o.value === groupId)?.label ||
                              `#${groupId}`,
                          )}{' '}
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.editForm.copy_accounts_from_group_ids =
                                    $.editForm.copy_accounts_from_group_ids.filter((id) => id !== groupId)
                                },
                                className: 'views-admin-groups-view__action-8',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'x', size: 'xs' })} />}
                            </LiquidButton>
                          }
                        </span>
                      ))}
                    </div>
                  ) : null}
                  {
                    <Select
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        modelValue: null,
                        options: [
                          {
                            value: null,
                            label: $.t('admin.groups.copyAccounts.selectPlaceholder'),
                          },
                          ...$.copyAccountsGroupOptionsForEdit.map((opt) => ({
                            ...opt,
                            disabled: $.editForm.copy_accounts_from_group_ids.includes(opt.value),
                          })),
                        ],
                        onChange: (value: any) => {
                          const val = String(value ?? '')
                          if (val && !$.editForm.copy_accounts_from_group_ids.includes(val)) {
                            $.editForm.copy_accounts_from_group_ids.push(val)
                          }
                        },
                      })}
                    />
                  }
                  {
                    <p data-s-cf547b76d="" className="input-hint">
                      {ui.text($.t('admin.groups.copyAccounts.hintEdit'))}
                    </p>
                  }
                </div>
              ) : null}
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.rateMultiplier'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-cf547b76d': '',
                          type: 'number',
                          step: '0.001',
                          min: '0.001',
                          required: true,
                          className: 'input',
                          'data-tour': 'group-form-multiplier',
                        },
                        ui.control(
                          'input',
                          'number',
                          $.editForm.rate_multiplier,
                          ($next: any) => {
                            $.editForm.rate_multiplier = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.rpmLimit'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-cf547b76d': '',
                          type: 'number',
                          min: '0',
                          step: '1',
                          className: 'input',
                          placeholder: $.t('admin.groups.form.rpmLimitPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'number',
                          $.editForm.rpm_limit,
                          ($next: any) => {
                            $.editForm.rpm_limit = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p data-s-cf547b76d="" className="input-hint">
                      {ui.text($.t('admin.groups.form.rpmLimitHint'))}
                    </p>
                  }
                </div>
              }
              {
                <OpenAIFastPolicyFields
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    idPrefix: 'edit-group-fast',
                    ultrafast: $.editForm.force_openai_ultrafast,
                    onUpdateUltrafast: ($next: any) => {
                      $.editForm.force_openai_ultrafast = $next
                    },
                    force: $.editForm.force_openai_fast,
                    onUpdateForce: ($next: any) => {
                      $.editForm.force_openai_fast = $next
                    },
                    free: $.editForm.free_openai_fast,
                    onUpdateFree: ($next: any) => {
                      $.editForm.free_openai_fast = $next
                    },
                  })}
                />
              }
                <div data-s-cf547b76d="">
                  {
                    <div data-s-cf547b76d="" className="group-form__label-row">
                      {
                        <label data-s-cf547b76d="" className="input-label">
                          {ui.text($.t('admin.groups.form.exclusive'))}
                        </label>
                      }
                      {
                        <HelpTooltip {...ui.props({ 'data-s-cf547b76d': '' })}>
                          {
                            <p data-s-cf547b76d="" className="group-form__tip-title">
                              {ui.text($.t('admin.groups.exclusiveTooltip.title'))}
                            </p>
                          }
                          {
                            <p data-s-cf547b76d="">
                              {ui.text($.t('admin.groups.exclusiveTooltip.description'))}
                            </p>
                          }
                          {
                            <p data-s-cf547b76d="" className="group-form__tip-example">
                              {
                                <Icon
                                  {...ui.props({ 'data-s-cf547b76d': '', name: 'lightbulb', size: 'xs' })}
                                />
                              }{' '}
                              {ui.text($.t('admin.groups.exclusiveTooltip.example'))}{' '}
                              {ui.text($.t('admin.groups.exclusiveTooltip.exampleContent'))}
                            </p>
                          }
                        </HelpTooltip>
                      }
                    </div>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-22">
                      <LiquidSwitch
                        checked={$.editForm.is_exclusive}
                        aria-label={$.t('admin.groups.form.exclusive')}
                        onCheckedChange={(checked) => {
                          $.editForm.is_exclusive = checked
                        }}
                      />
                      {
                        <span data-s-cf547b76d="" className="views-admin-groups-view__text-19">
                          {ui.text(
                            $.editForm.is_exclusive
                              ? $.t('admin.groups.exclusive')
                              : $.t('admin.groups.public'),
                          )}
                        </span>
                      }
                    </div>
                  }
                </div>
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.status'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        options: $.editStatusOptions,
                        modelValue: $.editForm.status,
                        onUpdateModelValue: ($next: any) => {
                          $.editForm.status = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="" className="group-form__section">
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-26">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="input-label">
                              {ui.text(
                                $.t('admin.groups.modelsList.title', {
                                  endpoint: '/v1/models',
                                }),
                              )}
                            </label>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-4">
                              {ui.text(
                                $.t('admin.groups.modelsList.hint', {
                                  endpoint: '/v1/models',
                                }),
                              )}
                            </p>
                          }
                        </div>
                      }
                      <LiquidSwitch
                        checked={$.editModelsListState.enabled}
                        aria-label={$.t('admin.groups.modelsList.title', { endpoint: '/v1/models' })}
                        onCheckedChange={(checked) => {
                          $.editModelsListState.enabled = checked
                        }}
                      />
                    </div>
                  }
                  {$.editModelsListState.enabled ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-27">
                      {!$.editModelsListLoading && $.editModelsListState.items.length > 0 ? (
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-28">
                          {
                            <span data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                              {ui.text(
                                $.t('admin.groups.modelsList.selectedSummary', {
                                  selected: $.editModelsListSelectedCount,
                                  total: $.editModelsListState.items.length,
                                }),
                              )}
                            </span>
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-29">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'views-admin-groups-view__action-9',
                                    onClick: () => {
                                      $.selectAllModelsListItems($.editModelsListState)
                                    },
                                  })}
                                >
                                  {ui.text($.t('admin.groups.modelsList.selectAll'))}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'views-admin-groups-view__action-10',
                                    onClick: () => {
                                      $.invertModelsListSelection($.editModelsListState)
                                    },
                                  })}
                                >
                                  {ui.text($.t('admin.groups.modelsList.invertSelection'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      ) : null}
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-30">
                          {$.editModelsListLoading ? (
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-5">
                              {ui.text($.t('admin.groups.modelsList.loading'))}
                            </p>
                          ) : $.editModelsListState.items.length === 0 ? (
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-5">
                              {ui.text($.t('admin.groups.modelsList.empty'))}
                            </p>
                          ) : null}
                          {ui.list($.editModelsListState.items, (item, index) => (
                            <div
                              key={item.id}
                              data-s-cf547b76d=""
                              className="views-admin-groups-view__panel-31"
                            >
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    {
                                      'data-s-cf547b76d': '',
                                      type: 'checkbox',
                                      className: 'views-admin-groups-view__field-4',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      item.selected,
                                      ($next: any) => {
                                        item.selected = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-20">
                                  {ui.text(item.id)}
                                </span>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    disabled: index === 0,
                                    className: 'views-admin-groups-view__action-11',
                                    onClick: () => {
                                      $.moveEditModelsListItem(index, index - 1)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-cf547b76d': '', name: 'arrowUp', size: 'sm' })}
                                    />
                                  }
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-cf547b76d': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    disabled: index === $.editModelsListState.items.length - 1,
                                    className: 'views-admin-groups-view__action-11',
                                    onClick: () => {
                                      $.moveEditModelsListItem(index, index + 1)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-cf547b76d': '', name: 'arrowDown', size: 'sm' })}
                                    />
                                  }
                                </LiquidButton>
                              }
                            </div>
                          ))}
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
                <div data-s-cf547b76d="" className="group-form__section">
                  <div className="flex items-center justify-between gap-3">
                    <span>{ui.text($.t('admin.groups.allowImageGeneration'))}</span>
                    <LiquidSwitch
                      checked={$.editForm.allow_image_generation}
                      aria-label={$.t('admin.groups.allowImageGeneration')}
                      onCheckedChange={(checked) => {
                        $.editForm.allow_image_generation = checked
                      }}
                    />
                  </div>
                </div>
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-47">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.openaiLive.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                          {ui.text($.t('admin.groups.openaiLive.allow'))}
                        </label>
                      }
                      <LiquidSwitch
                        checked={$.editForm.allow_live}
                        aria-label={$.t('admin.groups.openaiLive.allow')}
                        onCheckedChange={() => {
                          void $.toggleLive('edit')
                        }}
                      />
                    </div>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-11">
                      {ui.text($.t('admin.groups.openaiLive.hint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-47">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.ccsCodexWebsocket.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                          {ui.text($.t('admin.groups.ccsCodexWebsocket.allow'))}
                        </label>
                      }
                      <LiquidSwitch
                        checked={$.editForm.ccs_codex_ws_enabled}
                        aria-label={$.t('admin.groups.ccsCodexWebsocket.allow')}
                        onCheckedChange={(checked) => {
                          $.editForm.ccs_codex_ws_enabled = checked
                        }}
                      />
                    </div>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-11">
                      {ui.text($.t('admin.groups.ccsCodexWebsocket.hint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-47">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.openaiMessages.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                          {ui.text($.t('admin.groups.openaiMessages.allowDispatch'))}
                        </label>
                      }
                      <LiquidSwitch
                        checked={$.editForm.allow_messages_dispatch}
                        aria-label={$.t('admin.groups.openaiMessages.allowDispatch')}
                        onCheckedChange={(checked) => {
                          $.editForm.allow_messages_dispatch = checked
                        }}
                      />
                    </div>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-11">
                      {ui.text($.t('admin.groups.openaiMessages.allowDispatchHint'))}
                    </p>
                  }
                  {$.editForm.allow_messages_dispatch ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-46">
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-54">
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-55">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-56">
                                  {<div data-s-cf547b76d="" className="views-admin-groups-view__panel-57" />}
                                  {
                                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-9">
                                      {ui.text($.t('admin.groups.openaiMessages.familyMappingTitle'))}
                                    </label>
                                  }
                                </div>
                              }
                              {
                                <p data-s-cf547b76d="" className="views-admin-groups-view__description-4">
                                  {ui.text($.t('admin.groups.openaiMessages.familyMappingHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-58">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-59">
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <label data-s-cf547b76d="" className="input-label">
                                          {ui.text($.t('admin.groups.openaiMessages.opusModel'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-cf547b76d': '',
                                              type: 'text',
                                              placeholder: $.t(
                                                'admin.groups.openaiMessages.opusModelPlaceholder',
                                              ),
                                              className: 'input',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.editForm.opus_mapped_model,
                                              ($next: any) => {
                                                $.editForm.opus_mapped_model = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <label data-s-cf547b76d="" className="input-label">
                                          {ui.text($.t('admin.groups.openaiMessages.sonnetModel'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-cf547b76d': '',
                                              type: 'text',
                                              placeholder: $.t(
                                                'admin.groups.openaiMessages.sonnetModelPlaceholder',
                                              ),
                                              className: 'input',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.editForm.sonnet_mapped_model,
                                              ($next: any) => {
                                                $.editForm.sonnet_mapped_model = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <label data-s-cf547b76d="" className="input-label">
                                          {ui.text($.t('admin.groups.openaiMessages.haikuModel'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-cf547b76d': '',
                                              type: 'text',
                                              placeholder: $.t(
                                                'admin.groups.openaiMessages.haikuModelPlaceholder',
                                              ),
                                              className: 'input',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.editForm.haiku_mapped_model,
                                              ($next: any) => {
                                                $.editForm.haiku_mapped_model = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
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
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-60">
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-61">
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-62">
                                  {
                                    <div data-s-cf547b76d="">
                                      {
                                        <div
                                          data-s-cf547b76d=""
                                          className="views-admin-groups-view__panel-56"
                                        >
                                          {
                                            <div
                                              data-s-cf547b76d=""
                                              className="views-admin-groups-view__panel-63"
                                            />
                                          }
                                          {
                                            <label
                                              data-s-cf547b76d=""
                                              className="views-admin-groups-view__label-10"
                                            >
                                              {ui.text($.t('admin.groups.openaiMessages.exactMappingTitle'))}
                                            </label>
                                          }
                                        </div>
                                      }
                                      {
                                        <p
                                          data-s-cf547b76d=""
                                          className="views-admin-groups-view__description-12"
                                        >
                                          {ui.text($.t('admin.groups.openaiMessages.exactMappingHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-64">
                              {$.editForm.exact_model_mappings.length === 0 ? (
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-65">
                                  {
                                    <span data-s-cf547b76d="">
                                      {ui.text($.t('admin.groups.openaiMessages.noExactMappings'))}
                                    </span>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-cf547b76d': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: $.addEditMessagesDispatchMapping,
                                        className: 'views-admin-groups-view__action-13',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-cf547b76d': '', name: 'plus', size: 'sm' })}
                                        />
                                      }{' '}
                                      {ui.text($.t('admin.groups.openaiMessages.addExactMapping'))}
                                    </LiquidButton>
                                  }
                                </div>
                              ) : (
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-66">
                                  {ui.list($.editForm.exact_model_mappings, (row) => (
                                    <div
                                      key={$.getEditMessagesDispatchRowKey(row)}
                                      data-s-cf547b76d=""
                                      className="views-admin-groups-view__panel-67"
                                    >
                                      {
                                        <div
                                          data-s-cf547b76d=""
                                          className="views-admin-groups-view__panel-68"
                                        >
                                          {
                                            <div
                                              data-s-cf547b76d=""
                                              className="views-admin-groups-view__panel-69"
                                            >
                                              {
                                                <div data-s-cf547b76d="">
                                                  {
                                                    <label data-s-cf547b76d="" className="input-label">
                                                      {ui.text(
                                                        $.t('admin.groups.openaiMessages.claudeModel'),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-cf547b76d': '',
                                                          type: 'text',
                                                          placeholder: $.t(
                                                            'admin.groups.openaiMessages.claudeModelPlaceholder',
                                                          ),
                                                          className: 'views-admin-groups-view__field-8 input',
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'text',
                                                          row.claude_model,
                                                          ($next: any) => {
                                                            row.claude_model = $next
                                                          },
                                                          [],
                                                          undefined,
                                                        ),
                                                      )}
                                                    />
                                                  }
                                                </div>
                                              }
                                              {
                                                <div
                                                  data-s-cf547b76d=""
                                                  className="views-admin-groups-view__panel-70"
                                                >
                                                  {
                                                    <Icon
                                                      {...ui.props({
                                                        'data-s-cf547b76d': '',
                                                        name: 'arrowRight',
                                                        size: 'sm',
                                                        className: 'views-admin-groups-view__icon-6',
                                                      })}
                                                    />
                                                  }
                                                </div>
                                              }
                                              {
                                                <div data-s-cf547b76d="">
                                                  {
                                                    <label data-s-cf547b76d="" className="input-label">
                                                      {ui.text(
                                                        $.t('admin.groups.openaiMessages.targetModel'),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-cf547b76d': '',
                                                          type: 'text',
                                                          placeholder: $.t(
                                                            'admin.groups.openaiMessages.targetModelPlaceholder',
                                                          ),
                                                          className: 'views-admin-groups-view__field-8 input',
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'text',
                                                          row.target_model,
                                                          ($next: any) => {
                                                            row.target_model = $next
                                                          },
                                                          [],
                                                          undefined,
                                                        ),
                                                      )}
                                                    />
                                                  }
                                                </div>
                                              }
                                            </div>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-cf547b76d': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                onClick: () => {
                                                  $.removeEditMessagesDispatchMapping(row)
                                                },
                                                className: 'views-admin-groups-view__action-14',
                                                title: $.t('admin.groups.openaiMessages.removeExactMapping'),
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-cf547b76d': '',
                                                    name: 'trash',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </LiquidButton>
                                          }
                                        </div>
                                      }
                                    </div>
                                  ))}
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-cf547b76d': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: $.addEditMessagesDispatchMapping,
                                        className: 'views-admin-groups-view__action-15',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-cf547b76d': '', name: 'plus', size: 'sm' })}
                                        />
                                      }{' '}
                                      {ui.text($.t('admin.groups.openaiMessages.addExactMapping'))}
                                    </LiquidButton>
                                  }
                                </div>
                              )}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
            </form>
          ) : null}
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-cf547b76d': '',
            show: $.showDeleteDialog,
            title: $.t('admin.groups.deleteGroup'),
            message: $.deleteConfirmMessage,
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
            'data-s-cf547b76d': '',
            show: $.showUnsupportedLiveConfirm,
            title: $.t('admin.groups.openaiLive.unsupportedTitle'),
            message: $.t('admin.groups.openaiLive.unsupportedMessage'),
            confirmText: $.t('admin.groups.openaiLive.enableAnyway'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.confirmUnsupportedLive,
            onCancel: $.cancelUnsupportedLive,
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-cf547b76d': '',
            show: $.showSortModal,
            title: $.t('admin.groups.sortOrder'),
            width: 'normal',
            onClose: $.closeSortModal,
            slots: {
              footer: () => (
                <div className="flex justify-end gap-2">
                  <LiquidButton
                    type="button"
                    variant="outline"
                    onClick={$.closeSortModal}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                  <LiquidButton
                    type="button"
                    aria-busy={$.sortSubmitting}
                    onClick={$.saveSortOrder}
                    disabled={$.sortSubmitting}
                  >
                    <LoadingButtonContent
                      loading={$.sortSubmitting}
                      loadingText={$.t('common.saving')}
                    >
                      {ui.text($.t('common.save'))}
                    </LoadingButtonContent>
                  </LiquidButton>
                </div>
              ),
            },
          })}
        >
          <div className="groups-view__sort-body">
            <p className="text-xs text-muted-foreground">
              {ui.text($.t('admin.groups.sortOrderHint'))}
            </p>
            <SortableList
              {...ui.props({
                animation: 200,
                className: 'groups-view__sort-list',
                modelValue: $.sortableGroups,
                onUpdateModelValue: ($next: any) => {
                  $.sortableGroups = $next
                },
              })}
            >
              {ui.list($.sortableGroups, (group) => (
                <div key={group.id} className="groups-view__sort-item">
                  <Icon name="menu" size="sm" className="shrink-0 text-muted-foreground" />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm font-medium text-foreground">
                      {ui.text(group.name)}
                    </div>
                    {group.description ? (
                      <div className="truncate text-xs text-muted-foreground">
                        {ui.text(group.description)}
                      </div>
                    ) : null}
                  </div>
                  <span className="shrink-0 font-mono text-xs text-muted-foreground">
                    {'#'}
                    {ui.text(group.id)}
                  </span>
                </div>
              ))}
            </SortableList>
          </div>
        </BaseDialog>
      }
      {
        <GroupDynamicRatesModal
          {...ui.props({
            'data-s-cf547b76d': '',
            show: $.showDynamicRatesModal,
            group: $.dynamicRatesGroup,
            onClose: () => {
              $.showDynamicRatesModal = false
            },
            onSuccess: $.loadGroups,
          })}
        />
      }
      {
        <GroupRPMOverridesModal
          {...ui.props({
            'data-s-cf547b76d': '',
            show: $.showRPMOverridesModal,
            group: $.rpmOverridesGroup,
            onClose: () => {
              $.showRPMOverridesModal = false
            },
            onSuccess: $.loadGroups,
          })}
        />
      }
    </AppLayout>
  )
})
