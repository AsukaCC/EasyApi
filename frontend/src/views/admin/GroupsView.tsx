import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, computed, onMounted, onUnmounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useOnboardingStore } from '@/stores/onboarding'
import { adminAPI } from '@/api/admin'
import type { AdminGroup, CodexModelsManifestConfig, GroupPlatform, SubscriptionType } from '@/types'
import type { Column } from '@/components/common/types'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import HelpTooltip from '@/components/common/HelpTooltip'
import EmptyState from '@/components/common/EmptyState'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import GroupLevelRatesModal from '@/components/admin/group/GroupLevelRatesModal'
import GroupRPMOverridesModal from '@/components/admin/group/GroupRPMOverridesModal'
import GroupTranslationsFields from '@/components/admin/group/GroupTranslationsFields'
import type { GroupI18n } from '@/types'
import GroupCapacityBadge from '@/components/common/GroupCapacityBadge'
import ReasoningEffortPolicyFields from '@/components/admin/group/ReasoningEffortPolicyFields'
import CodexManifestAccountsField from '@/components/admin/group/CodexManifestAccountsField'
import OpenAIFastPolicyFields from '@/components/admin/group/OpenAIFastPolicyFields'
import PricingEntryCard from '@/components/admin/channel/PricingEntryCard'
import type { PricingFormEntry } from '@/components/admin/channel/types'
import {
  apiIntervalsToForm,
  createDefaultTimePricingForm,
  formIntervalsToAPI,
  formReasoningEffortMultipliersToAPI,
  mTokToPerToken,
  perTokenToMTok,
  toNullableNumber,
  validateReasoningEffortMultipliers,
} from '@/components/admin/channel/types'
import type { ChannelModelPricing } from '@/api/admin/channels'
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
  createModelsListState as createInitialModelsListState,
  invertModelsListSelection,
  moveModelsListItem,
  selectAllModelsListItems,
  setModelsListCandidates,
} from './groupsModelsList'
import GroupModelForwardingFields from '@/components/admin/group/GroupModelForwardingFields'
import type { ModelMappingEntry } from '@/composables/useModelWhitelist'
import { isValidModelForwarding } from '@/utils/modelForwarding'
import { createModelsListCandidatesTracker } from './groupsModelsListCandidates'
import {
  isProfitControlPlatform,
  profitPercentToDecimal,
  profitDecimalToPercent,
  validateProfitControlFormState,
  type ProfitControlFormState,
} from './groupsProfitControl'
import {
  normalizeReasoningEffortOverLimit,
  normalizeReasoningEffortForPlatform,
  reasoningEffortMappingsToAPI,
  reasoningEffortMappingsToRows,
  reasoningEffortOverLimitDowngrade,
  supportsReasoningEffortPolicyPlatform,
  type ReasoningEffortMappingRow,
} from './groupsReasoningEffort'
import { normalizeGroupOpenAIFast, supportsGroupOpenAIFast } from './groupsOpenAIFast'
import {
  getDefaultImagePreviewPrice,
  getImagePricePlaceholder,
  imagePricingI18nKey,
} from './groupsImagePricing'
import './GroupsView.css'

import * as ui from '@/ui/view'

export default ui.view('GroupsView', [], [], [], (ctx) => {
  const emptyGroupPricing = (): PricingFormEntry => ({
    models: [],
    billing_mode: 'token',
    input_price: null,
    output_price: null,
    cache_write_price: null,
    cache_write_1h_price: null,
    cache_write_12h_price: null,
    cache_read_price: null,
    reasoning_effort_multipliers: null,
    image_input_price: null,
    image_cache_read_price: null,
    image_output_price: null,
    per_request_price: null,
    intervals: [],
    time_pricing: createDefaultTimePricingForm(),
  })

  const addGroupPricing = (entries: PricingFormEntry[]) => entries.push(emptyGroupPricing())

  const groupPricingFromAPI = (pricing: ChannelModelPricing[] | undefined): PricingFormEntry[] =>
    (pricing || []).map((entry) => ({
      models: entry.models || [],
      billing_mode: entry.billing_mode || 'token',
      input_price: perTokenToMTok(entry.input_price),
      output_price: perTokenToMTok(entry.output_price),
      cache_write_price: perTokenToMTok(entry.cache_write_price),
      cache_write_1h_price: perTokenToMTok(entry.cache_write_1h_price),
      cache_write_12h_price: perTokenToMTok(entry.cache_write_12h_price),
      cache_read_price: perTokenToMTok(entry.cache_read_price),
      reasoning_effort_multipliers: entry.reasoning_effort_multipliers
        ? { ...entry.reasoning_effort_multipliers }
        : null,
      image_input_price: perTokenToMTok(entry.image_input_price),
      image_cache_read_price: perTokenToMTok(entry.image_cache_read_price),
      image_output_price: perTokenToMTok(entry.image_output_price),
      per_request_price: entry.per_request_price,
      intervals: apiIntervalsToForm(entry.intervals || []),
      time_pricing: createDefaultTimePricingForm(),
    }))

  const groupPricingToAPI = (pricing: PricingFormEntry[], platform: string): ChannelModelPricing[] =>
    pricing
      .filter((entry) => entry.models.length > 0)
      .map((entry) => ({
        platform,
        models: entry.models,
        billing_mode: entry.billing_mode,
        input_price: mTokToPerToken(entry.input_price),
        output_price: mTokToPerToken(entry.output_price),
        cache_write_price: mTokToPerToken(entry.cache_write_price),
        cache_write_1h_price: mTokToPerToken(entry.cache_write_1h_price),
        cache_write_12h_price: mTokToPerToken(entry.cache_write_12h_price),
        cache_read_price: mTokToPerToken(entry.cache_read_price),
        reasoning_effort_multipliers: formReasoningEffortMultipliersToAPI(entry.reasoning_effort_multipliers),
        image_input_price: mTokToPerToken(entry.image_input_price),
        image_cache_read_price: mTokToPerToken(entry.image_cache_read_price),
        image_output_price: mTokToPerToken(entry.image_output_price),
        per_request_price: toNullableNumber(entry.per_request_price),
        intervals: entry.billing_mode === 'token' ? [] : formIntervalsToAPI(entry.intervals || []),
        time_pricing: null,
      }))

  const { t } = useI18n()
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
    { key: 'id', label: t('admin.groups.columns.id'), sortable: true },
    {
      key: 'billing_type',
      label: t('admin.groups.columns.billingType'),
      sortable: true,
    },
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
    { key: 'status', label: t('admin.groups.columns.status'), sortable: true },
    { key: 'actions', label: t('admin.groups.columns.actions'), sortable: false },
  ])

  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => !ALWAYS_VISIBLE_COLUMNS.has(col.key)),
  )
  const hiddenColumns = reactive<Set<string>>(new Set())
  const showColumnDropdown = ref(false)
  const columnDropdownRef = ref<HTMLElement | null>(null)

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
    () => isColumnVisible('usage') || isColumnVisible('billing_type'),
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

    if (wasHidden && (key === 'usage' || key === 'billing_type')) {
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

  const subscriptionTypeOptions = computed(() => [
    { value: 'standard', label: t('admin.groups.subscription.standard') },
    { value: 'subscription', label: t('admin.groups.subscription.subscription') },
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
  const showLevelRatesModal = ref(false)
  const levelRatesGroup = ref<AdminGroup | null>(null)
  const showRPMOverridesModal = ref(false)
  const rpmOverridesGroup = ref<AdminGroup | null>(null)
  const sortableGroups = ref<AdminGroup[]>([])
  const createMessagesDispatchDefaults = createDefaultMessagesDispatchFormState()
  const editMessagesDispatchDefaults = createDefaultMessagesDispatchFormState()
  const createModelsListState = reactive(createInitialModelsListState())
  const editModelForwarding = ref<ModelMappingEntry[]>([])
  const editModelsListState = reactive(createInitialModelsListState())
  const createModelsListLoading = ref(false)
  const editModelsListLoading = ref(false)
  type ReasoningEffortPolicyFieldsExpose = {
    validate: () => boolean
    resetValidation: () => void
  }
  const createReasoningEffortPolicyRef = ref<ReasoningEffortPolicyFieldsExpose | null>(null)
  const editReasoningEffortPolicyRef = ref<ReasoningEffortPolicyFieldsExpose | null>(null)

  // 固定账号获取 Codex Model Manifest（仅 openai 分组编辑对话框）
  type CodexManifestAccountsFieldExpose = {
    validate: () => boolean
    resetValidation: () => void
  }
  const editCodexManifestRef = ref<CodexManifestAccountsFieldExpose | null>(null)
  const createCodexManifestDefaults = (): CodexModelsManifestConfig => ({
    enabled: false,
    account_ids: [],
    fallback_to_scheduler: false,
  })
  const editCodexManifestConfig = ref<CodexModelsManifestConfig>(createCodexManifestDefaults())
  const editCodexManifestAccountNames = ref<Record<string, string>>({})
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
    description: '',
    platform: 'openai' as const,
    rate_multiplier: 1.0,
    is_exclusive: false,
    subscription_type: 'standard' as SubscriptionType,
    daily_limit_points: null as number | null,
    weekly_limit_points: null as number | null,
    monthly_limit_points: null as number | null,
    long_context_pricing_enabled: true,
    model_pricing: [] as PricingFormEntry[],
    // 图片生成计费配置
    image_count_billing: false,
    allow_image_generation: false,
    image_rate_independent: false,
    image_rate_multiplier: 1,
    image_price_1k: null as number | null,
    image_price_2k: null as number | null,
    image_price_4k: null as number | null,
    // Codex 网页搜索按次计费（仅 openai 平台使用）；null = 使用默认价 0.01
    web_search_price_per_call: null as number | null,
    search_price_per_1k: null as number | null,
    audio_realtime_price_per_min: null as number | null,
    audio_tts_price_per_million_chars: null as number | null,
    audio_stt_price_per_hour: null as number | null,
    // 高峰时段倍率配置
    peak_rate_enabled: false,
    peak_start: '',
    peak_end: '',
    peak_rate_multiplier: 1.0,
    // 分组利润控制；界面按百分比输入，提交时转小数
    profit_control_enabled: false,
    profit_min_margin_percent: 0,
    profit_safety_buffer_percent: 0,
    // OpenAI Messages 调度配置（仅 openai 平台使用）
    allow_messages_dispatch: false,
    allow_live: false,
    ccs_codex_ws_enabled: false,
    opus_mapped_model: createMessagesDispatchDefaults.opus_mapped_model,
    sonnet_mapped_model: createMessagesDispatchDefaults.sonnet_mapped_model,
    haiku_mapped_model: createMessagesDispatchDefaults.haiku_mapped_model,
    exact_model_mappings: [] as MessagesDispatchMappingRow[],
    // 账号过滤控制
    require_oauth_only: false,
    require_privacy_set: false,
    // 从分组复制账号
    copy_accounts_from_group_ids: [] as string[],
    // 分组级 RPM 限制（每用户每分钟最大请求数；0 = 不限制）
    rpm_limit: 0 as number,
    force_openai_fast: false,
    force_openai_ultrafast: false,
    free_openai_fast: false,
    max_reasoning_effort: '',
    max_reasoning_effort_over_limit: reasoningEffortOverLimitDowngrade,
    reasoning_effort_mappings: [] as ReasoningEffortMappingRow[],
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
    description: '',
    platform: 'openai' as const,
    rate_multiplier: 1.0,
    is_exclusive: false,
    status: 'active' as 'active' | 'inactive',
    subscription_type: 'standard' as SubscriptionType,
    daily_limit_points: null as number | null,
    weekly_limit_points: null as number | null,
    monthly_limit_points: null as number | null,
    long_context_pricing_enabled: true,
    model_pricing: [] as PricingFormEntry[],
    // 图片生成计费配置
    image_count_billing: false,
    allow_image_generation: false,
    image_rate_independent: false,
    image_rate_multiplier: 1,
    image_price_1k: null as number | null,
    image_price_2k: null as number | null,
    image_price_4k: null as number | null,
    // Codex 网页搜索按次计费（仅 openai 平台使用）；null = 使用默认价 0.01
    web_search_price_per_call: null as number | null,
    search_price_per_1k: null as number | null,
    audio_realtime_price_per_min: null as number | null,
    audio_tts_price_per_million_chars: null as number | null,
    audio_stt_price_per_hour: null as number | null,
    // 高峰时段倍率配置
    peak_rate_enabled: false,
    peak_start: '',
    peak_end: '',
    peak_rate_multiplier: 1.0,
    // 分组利润控制；界面按百分比输入，提交时转小数
    profit_control_enabled: false,
    profit_min_margin_percent: 0,
    profit_safety_buffer_percent: 0,
    // OpenAI Messages 调度配置（仅 openai 平台使用）
    allow_messages_dispatch: false,
    allow_live: false,
    ccs_codex_ws_enabled: false,
    default_mapped_model: '',
    opus_mapped_model: editMessagesDispatchDefaults.opus_mapped_model,
    sonnet_mapped_model: editMessagesDispatchDefaults.sonnet_mapped_model,
    haiku_mapped_model: editMessagesDispatchDefaults.haiku_mapped_model,
    exact_model_mappings: [] as MessagesDispatchMappingRow[],
    // 账号过滤控制
    require_oauth_only: false,
    require_privacy_set: false,
    // 从分组复制账号
    copy_accounts_from_group_ids: [] as string[],
    // 分组级 RPM 限制（每用户每分钟最大请求数；0 = 不限制）
    rpm_limit: 0 as number,
    force_openai_fast: false,
    force_openai_ultrafast: false,
    free_openai_fast: false,
    max_reasoning_effort: '',
    max_reasoning_effort_over_limit: reasoningEffortOverLimitDowngrade,
    reasoning_effort_mappings: [] as ReasoningEffortMappingRow[],
  })

  for (const form of [createForm, editForm]) {
    watch(
      () => form.allow_image_generation,
      (enabled) => {
        if (!enabled) form.image_count_billing = false
      },
    )
  }
  type ImagePricingFormState = {
    platform: GroupPlatform
    image_count_billing: boolean
    allow_image_generation: boolean
    rate_multiplier: number
    image_rate_independent: boolean
    image_rate_multiplier: number
    image_price_1k: number | string | null
    image_price_2k: number | string | null
    image_price_4k: number | string | null
    peak_rate_enabled: boolean
    peak_start: string
    peak_end: string
    peak_rate_multiplier: number
  }

  const imagePricingTiers = [
    { key: 'image_price_1k', label: '1K' },
    { key: 'image_price_2k', label: '2K' },
    { key: 'image_price_4k', label: '4K' },
  ] as const

  const normalizePreviewNumber = (value: number | string | null | undefined, fallback = 0) => {
    if (value === null || value === undefined || value === '') {
      return fallback
    }
    const parsed = Number(value)
    return Number.isFinite(parsed) ? parsed : fallback
  }

  const parsePreviewPrice = (value: number | string | null | undefined) => {
    if (value === null || value === undefined || value === '') {
      return null
    }
    const parsed = Number(value)
    return Number.isFinite(parsed) && parsed >= 0 ? parsed : null
  }

  const formatImagePricePreview = (value: number | string | null | undefined) => {
    if (value === null || value === undefined || value === '') {
      return t('admin.groups.imagePricing.notConfigured')
    }
    const price = Number(value)
    if (!Number.isFinite(price) || price < 0) {
      return t('admin.groups.imagePricing.notConfigured')
    }
    return `$${price.toFixed(6).replace(/0+$/, '').replace(/\.$/, '')}`
  }

  const buildImageFinalPricePreview = (form: ImagePricingFormState) => {
    const imageMultiplier = normalizePreviewNumber(form.rate_multiplier, 1)
    const multiplier = imageMultiplier
    return imagePricingTiers.map((tier) => {
      const basePrice = parsePreviewPrice(form[tier.key]) ?? getDefaultImagePreviewPrice(tier.key)
      return {
        label: tier.label,
        value:
          basePrice !== null
            ? formatImagePricePreview(basePrice * multiplier)
            : t('admin.groups.imagePricing.notConfigured'),
      }
    })
  }

  const createImageFinalPricePreview = computed(() => buildImageFinalPricePreview(createForm))
  const editImageFinalPricePreview = computed(() => buildImageFinalPricePreview(editForm))
  // Codex 网页搜索单次默认价（与后端 defaultWebSearchPricePerCall 一致，官方 $10/1000 次）
  const DEFAULT_WEB_SEARCH_PRICE_PER_CALL = 0.01

  const buildWebSearchFinalPricePreview = (form: {
    web_search_price_per_call: number | string | null
    rate_multiplier: number | string | null
  }) => {
    const basePrice = parsePreviewPrice(form.web_search_price_per_call) ?? DEFAULT_WEB_SEARCH_PRICE_PER_CALL
    const multiplier = normalizePreviewNumber(form.rate_multiplier, 1)
    return formatImagePricePreview(basePrice * multiplier)
  }

  const createWebSearchFinalPricePreview = computed(() => buildWebSearchFinalPricePreview(createForm))
  const editWebSearchFinalPricePreview = computed(() => buildWebSearchFinalPricePreview(editForm))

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
    createForm.image_count_billing = false
    createForm.allow_image_generation = false
    createForm.image_rate_independent = false
    createForm.image_rate_multiplier = 1
    createForm.image_price_1k = null
    createForm.image_price_2k = null
    createForm.image_price_4k = null
    createForm.long_context_pricing_enabled = true
    createForm.model_pricing = []
    createForm.web_search_price_per_call = null
    createForm.search_price_per_1k = null
    createForm.audio_realtime_price_per_min = null
    createForm.audio_tts_price_per_million_chars = null
    createForm.audio_stt_price_per_hour = null
    createForm.peak_rate_enabled = false
    createForm.peak_start = ''
    createForm.peak_end = ''
    createForm.peak_rate_multiplier = 1.0
    createForm.profit_control_enabled = false
    createForm.profit_min_margin_percent = 0
    createForm.profit_safety_buffer_percent = 0
    resetMessagesDispatchFormState(createForm)
    createForm.allow_live = false
    createForm.ccs_codex_ws_enabled = false
    createForm.require_oauth_only = false
    createForm.require_privacy_set = false
    createForm.copy_accounts_from_group_ids = []
    createForm.rpm_limit = 0
    createForm.force_openai_fast = false
    createForm.force_openai_ultrafast = false
    createForm.free_openai_fast = false
    createForm.max_reasoning_effort = ''
    createForm.max_reasoning_effort_over_limit = reasoningEffortOverLimitDowngrade
    createForm.reasoning_effort_mappings = []
    createReasoningEffortPolicyRef.value?.resetValidation()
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

  // 利润控制表单辅助（换算与校验逻辑见 groupsProfitControl.ts，便于单测）。
  const percentToDecimal = profitPercentToDecimal
  const decimalToPercent = profitDecimalToPercent

  const validateProfitControlForm = (form: ProfitControlFormState): boolean => {
    const errorKey = validateProfitControlFormState(form)
    if (errorKey) {
      appStore.showError(t(`admin.groups.profitControl.${errorKey}`))
      return false
    }
    return true
  }

  const validateGroupReasoningMultipliers = (pricing: PricingFormEntry[]): boolean => {
    for (const entry of pricing) {
      const error = validateReasoningEffortMultipliers(entry.reasoning_effort_multipliers, t)
      if (error) {
        appStore.showError(`${entry.models.join(', ') || t('admin.channels.form.unnamed')}: ${error}`)
        return false
      }
    }
    return true
  }

  const handleCreateGroup = async () => {
    if (!validateGroupReasoningMultipliers(createForm.model_pricing)) return
    if (!createForm.name.trim()) {
      appStore.showError(t('admin.groups.nameRequired'))
      return
    }
    if (
      supportsReasoningEffortPolicyPlatform(createForm.platform) &&
      createReasoningEffortPolicyRef.value &&
      !createReasoningEffortPolicyRef.value.validate()
    ) {
      return
    }
    if (!validateProfitControlForm(createForm)) {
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
        max_reasoning_effort_over_limit: normalizeReasoningEffortOverLimit(
          createForm.max_reasoning_effort_over_limit,
        ),
        model_pricing: groupPricingToAPI(createForm.model_pricing, createForm.platform),
        daily_limit_points: normalizeOptionalLimit(createForm.daily_limit_points as number | string | null),
        weekly_limit_points: normalizeOptionalLimit(createForm.weekly_limit_points as number | string | null),
        monthly_limit_points: normalizeOptionalLimit(
          createForm.monthly_limit_points as number | string | null,
        ),
        models_list_config: buildModelsListConfig(createModelsListState),
        // 创建时固定账号 manifest 固定发送关闭状态（后端创建路径禁止开启）
        codex_models_manifest_config: createCodexManifestDefaults(),
        messages_dispatch_model_config: messagesDispatchFormStateToConfig({
          allow_messages_dispatch: createForm.allow_messages_dispatch,
          opus_mapped_model: createForm.opus_mapped_model,
          sonnet_mapped_model: createForm.sonnet_mapped_model,
          haiku_mapped_model: createForm.haiku_mapped_model,
          exact_model_mappings: createForm.exact_model_mappings,
        }),
        reasoning_effort_mappings: reasoningEffortMappingsToAPI(createForm.reasoning_effort_mappings),
        // 利润控制：界面百分比转小数提交
        profit_control_enabled:
          isProfitControlPlatform(createForm.platform) && createForm.profit_control_enabled,
        profit_min_margin: percentToDecimal(createForm.profit_min_margin_percent),
        profit_safety_buffer: percentToDecimal(createForm.profit_safety_buffer_percent),
      }
      delete (requestData as Record<string, unknown>).profit_min_margin_percent
      delete (requestData as Record<string, unknown>).profit_safety_buffer_percent
      // v-model.number 清空输入框时产生 ""，转为 null 让后端设为无限制
      const emptyToNull = (v: any) => (v === '' ? null : v)
      requestData.daily_limit_points = emptyToNull(requestData.daily_limit_points)
      requestData.weekly_limit_points = emptyToNull(requestData.weekly_limit_points)
      requestData.monthly_limit_points = emptyToNull(requestData.monthly_limit_points)
      requestData.image_rate_multiplier = normalizeRateMultiplier(requestData.image_rate_multiplier)
      // 媒体价格输入清空时 v-model.number 产生 ""，直接提交会被后端 *float64 反序列化拒绝（400），
      // 创建时按"未配置"（null）处理。
      requestData.image_price_1k = emptyToNull(requestData.image_price_1k)
      requestData.image_price_2k = emptyToNull(requestData.image_price_2k)
      requestData.image_price_4k = emptyToNull(requestData.image_price_4k)
      requestData.search_price_per_1k = emptyToNull(requestData.search_price_per_1k)
      requestData.audio_realtime_price_per_min = emptyToNull(requestData.audio_realtime_price_per_min)
      requestData.audio_tts_price_per_million_chars = emptyToNull(
        requestData.audio_tts_price_per_million_chars,
      )
      requestData.audio_stt_price_per_hour = emptyToNull(requestData.audio_stt_price_per_hour)
      requestData.web_search_price_per_call = emptyToNull(requestData.web_search_price_per_call)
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
    editForm.i18n = Object.fromEntries(
      Object.entries(group.i18n || {}).map(([locale, text]) => [locale, { ...text }]),
    )
    editForm.description = group.description || ''
    editForm.platform = 'openai'
    editForm.rate_multiplier = group.rate_multiplier
    editForm.is_exclusive = group.is_exclusive
    editForm.status = group.status
    editForm.subscription_type = group.subscription_type || 'standard'
    editForm.daily_limit_points = group.daily_limit_points ?? group.daily_limit_usd
    editForm.weekly_limit_points = group.weekly_limit_points ?? group.weekly_limit_usd
    editForm.monthly_limit_points = group.monthly_limit_points ?? group.monthly_limit_usd
    editForm.long_context_pricing_enabled = group.long_context_pricing_enabled ?? true
    editForm.model_pricing = groupPricingFromAPI(group.model_pricing)
    editForm.allow_image_generation = group.allow_image_generation ?? false
    editForm.image_count_billing = group.image_count_billing ?? false
    editForm.image_rate_independent = group.image_rate_independent ?? false
    editForm.image_rate_multiplier = group.image_rate_multiplier ?? 1
    editForm.image_price_1k = group.image_price_1k
    editForm.image_price_2k = group.image_price_2k
    editForm.image_price_4k = group.image_price_4k
    editForm.web_search_price_per_call = group.web_search_price_per_call ?? null
    editForm.search_price_per_1k = group.search_price_per_1k ?? null
    editForm.audio_realtime_price_per_min = group.audio_realtime_price_per_min ?? null
    editForm.audio_tts_price_per_million_chars = group.audio_tts_price_per_million_chars ?? null
    editForm.audio_stt_price_per_hour = group.audio_stt_price_per_hour ?? null
    editForm.peak_rate_enabled = group.peak_rate_enabled ?? false
    editForm.peak_start = group.peak_start ?? ''
    editForm.peak_end = group.peak_end ?? ''
    editForm.peak_rate_multiplier = group.peak_rate_multiplier ?? 1.0
    editForm.profit_control_enabled = group.profit_control_enabled ?? false
    editForm.profit_min_margin_percent = decimalToPercent(group.profit_min_margin ?? 0)
    editForm.profit_safety_buffer_percent = decimalToPercent(group.profit_safety_buffer ?? 0)
    const messagesDispatchFormState = messagesDispatchConfigToFormState(group.messages_dispatch_model_config)
    editForm.allow_messages_dispatch =
      group.allow_messages_dispatch || messagesDispatchFormState.allow_messages_dispatch
    editForm.allow_live = group.allow_live ?? false
    editForm.ccs_codex_ws_enabled = group.ccs_codex_ws_enabled ?? false
    editForm.opus_mapped_model = messagesDispatchFormState.opus_mapped_model
    editForm.sonnet_mapped_model = messagesDispatchFormState.sonnet_mapped_model
    editForm.haiku_mapped_model = messagesDispatchFormState.haiku_mapped_model
    editForm.exact_model_mappings = messagesDispatchFormState.exact_model_mappings
    editForm.require_oauth_only = group.require_oauth_only ?? false
    editForm.require_privacy_set = group.require_privacy_set ?? false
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
    editForm.max_reasoning_effort = normalizeReasoningEffortForPlatform(
      group.platform,
      group.max_reasoning_effort,
    )
    editForm.max_reasoning_effort_over_limit = normalizeReasoningEffortOverLimit(
      group.max_reasoning_effort_over_limit,
    )
    editForm.reasoning_effort_mappings = reasoningEffortMappingsToRows(
      group.reasoning_effort_mappings,
      group.platform,
    )
    editModelForwarding.value = Object.entries(group.model_forwarding ?? {}).map(([from, to]) => ({
      from,
      to,
    }))
    resetModelsListState(editModelsListState, group.models_list_config)
    // 固定账号 manifest 配置：回显配置并异步解析已存账号名称（失败显示 #<id>）
    const savedCodexManifestConfig = group.codex_models_manifest_config ?? createCodexManifestDefaults()
    editCodexManifestConfig.value = {
      enabled: savedCodexManifestConfig.enabled ?? false,
      account_ids: [...(savedCodexManifestConfig.account_ids ?? [])],
      fallback_to_scheduler: savedCodexManifestConfig.fallback_to_scheduler ?? false,
    }
    editCodexManifestAccountNames.value = {}
    for (const id of editCodexManifestConfig.value.account_ids) {
      adminAPI.accounts
        .getById(id)
        .then((account) => {
          editCodexManifestAccountNames.value = {
            ...editCodexManifestAccountNames.value,
            [id]: account.name,
          }
        })
        .catch(() => {
          // 无法解析名称时由组件回退展示 #<id>，提示管理员清理旧 ID。
        })
    }
    // 加载模型路由规则（异步加载账号名称）
    loadModelsListCandidates('edit', group.id, group.platform)
    showEditModal.value = true
  }

  const closeEditModal = () => {
    showEditModal.value = false
    editingGroup.value = null
    editForm.max_reasoning_effort = ''
    editForm.max_reasoning_effort_over_limit = reasoningEffortOverLimitDowngrade
    editForm.reasoning_effort_mappings = []
    editReasoningEffortPolicyRef.value?.resetValidation()
    editForm.copy_accounts_from_group_ids = []
    editForm.peak_rate_enabled = false
    editForm.peak_start = ''
    editForm.peak_end = ''
    editForm.peak_rate_multiplier = 1.0
    editForm.profit_control_enabled = false
    editForm.profit_min_margin_percent = 0
    editForm.profit_safety_buffer_percent = 0
    editForm.long_context_pricing_enabled = true
    editForm.force_openai_fast = false
    editForm.force_openai_ultrafast = false
    editForm.free_openai_fast = false
    editForm.model_pricing = []
    editForm.web_search_price_per_call = null
    editForm.search_price_per_1k = null
    editForm.audio_realtime_price_per_min = null
    editForm.audio_tts_price_per_million_chars = null
    editForm.audio_stt_price_per_hour = null
    resetMessagesDispatchFormState(editForm)
    editForm.allow_live = false
    editForm.ccs_codex_ws_enabled = false
    editModelForwarding.value = []
    resetModelsListState(editModelsListState)
    editCodexManifestConfig.value = createCodexManifestDefaults()
    editCodexManifestAccountNames.value = {}
    editCodexManifestRef.value?.resetValidation?.()
  }

  const handleUpdateGroup = async () => {
    if (!validateGroupReasoningMultipliers(editForm.model_pricing)) return
    if (!editingGroup.value) return
    if (!editForm.name.trim()) {
      appStore.showError(t('admin.groups.nameRequired'))
      return
    }
    if (
      supportsReasoningEffortPolicyPlatform(editForm.platform) &&
      editReasoningEffortPolicyRef.value &&
      !editReasoningEffortPolicyRef.value.validate()
    ) {
      return
    }
    if (!isValidModelForwarding(editModelForwarding.value)) {
      appStore.showError(t('admin.groups.modelForwardingInvalid'))
      return
    }
    if (!validateProfitControlForm(editForm)) {
      return
    }
    // 固定账号 manifest：开启后至少一个账号，前端阻止提交并提示。
    if (
      editForm.platform === 'openai' &&
      editCodexManifestConfig.value.enabled &&
      editCodexManifestConfig.value.account_ids.length === 0
    ) {
      appStore.showError(t('admin.groups.codexModelsManifest.selectAtLeastOne'))
      editCodexManifestRef.value?.validate()
      return
    }

    submitting.value = true
    try {
      const payload = {
        ...editForm,
        force_openai_fast: normalizeGroupOpenAIFast(editForm.platform, editForm.force_openai_fast),
        force_openai_ultrafast: normalizeGroupOpenAIFast(editForm.platform, editForm.force_openai_ultrafast),
        free_openai_fast: normalizeGroupOpenAIFast(editForm.platform, editForm.free_openai_fast),
        max_reasoning_effort_over_limit: normalizeReasoningEffortOverLimit(
          editForm.max_reasoning_effort_over_limit,
        ),
        model_pricing: groupPricingToAPI(editForm.model_pricing, editForm.platform),
        daily_limit_points: normalizeOptionalLimit(editForm.daily_limit_points as number | string | null),
        weekly_limit_points: normalizeOptionalLimit(editForm.weekly_limit_points as number | string | null),
        monthly_limit_points: normalizeOptionalLimit(editForm.monthly_limit_points as number | string | null),
        model_forwarding: Object.fromEntries(
          editModelForwarding.value.map((row) => [row.from.trim(), row.to.trim()]),
        ),
        models_list_config: buildModelsListConfig(editModelsListState),
        codex_models_manifest_config: {
          enabled: editCodexManifestConfig.value.enabled,
          account_ids: [...editCodexManifestConfig.value.account_ids],
          fallback_to_scheduler: editCodexManifestConfig.value.fallback_to_scheduler,
        },
        messages_dispatch_model_config: messagesDispatchFormStateToConfig({
          allow_messages_dispatch: editForm.allow_messages_dispatch,
          opus_mapped_model: editForm.opus_mapped_model,
          sonnet_mapped_model: editForm.sonnet_mapped_model,
          haiku_mapped_model: editForm.haiku_mapped_model,
          exact_model_mappings: editForm.exact_model_mappings,
        }),
        reasoning_effort_mappings: reasoningEffortMappingsToAPI(editForm.reasoning_effort_mappings),
        // 利润控制：界面百分比转小数提交
        profit_control_enabled: isProfitControlPlatform(editForm.platform) && editForm.profit_control_enabled,
        profit_min_margin: percentToDecimal(editForm.profit_min_margin_percent),
        profit_safety_buffer: percentToDecimal(editForm.profit_safety_buffer_percent),
      }
      delete (payload as Record<string, unknown>).profit_min_margin_percent
      delete (payload as Record<string, unknown>).profit_safety_buffer_percent
      // v-model.number 清空输入框时产生 ""，转为 null 让后端设为无限制
      const emptyToNull = (v: any) => (v === '' ? null : v)
      payload.daily_limit_points = emptyToNull(payload.daily_limit_points)
      payload.weekly_limit_points = emptyToNull(payload.weekly_limit_points)
      payload.monthly_limit_points = emptyToNull(payload.monthly_limit_points)
      payload.image_rate_multiplier = normalizeRateMultiplier(payload.image_rate_multiplier)
      // 媒体价格输入清空时 v-model.number 产生 ""，直接提交会被后端 *float64 反序列化拒绝（400）。
      // 更新语义中 null 表示"不修改"，因此清空后的字段发送 -1：后端 normalizePrice 将负价归一为
      // NULL，从而真正清除已配置的价格。
      const emptyPriceToClear = (v: any) => (v === '' || v === null ? -1 : v)
      payload.image_price_1k = emptyPriceToClear(payload.image_price_1k)
      payload.image_price_2k = emptyPriceToClear(payload.image_price_2k)
      payload.image_price_4k = emptyPriceToClear(payload.image_price_4k)
      payload.search_price_per_1k = emptyPriceToClear(payload.search_price_per_1k)
      payload.audio_realtime_price_per_min = emptyPriceToClear(payload.audio_realtime_price_per_min)
      payload.audio_tts_price_per_million_chars = emptyPriceToClear(payload.audio_tts_price_per_million_chars)
      payload.audio_stt_price_per_hour = emptyPriceToClear(payload.audio_stt_price_per_hour)
      payload.web_search_price_per_call = emptyPriceToClear(payload.web_search_price_per_call)
      payload.peak_rate_enabled = editForm.peak_rate_enabled
      payload.peak_start = editForm.peak_start
      payload.peak_end = editForm.peak_end
      payload.peak_rate_multiplier = normalizeRateMultiplier(editForm.peak_rate_multiplier)
      await adminAPI.groups.update(editingGroup.value.id, payload)
      appStore.showSuccess(t('admin.groups.groupUpdated'))
      closeEditModal()
      loadGroups()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.groups.failedToUpdate'))
      console.error('Error updating group:', error)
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

  const handleLevelRates = (group: AdminGroup) => {
    levelRatesGroup.value = group
    showLevelRatesModal.value = true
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

  // 监听 subscription_type 变化，订阅模式时 is_exclusive 默认为 true；标准模式清空高峰配置
  watch(
    () => createForm.subscription_type,
    (newVal) => {
      if (newVal === 'subscription') {
        createForm.is_exclusive = true
      } else {
        createForm.peak_rate_enabled = false
        createForm.peak_start = ''
        createForm.peak_end = ''
        createForm.peak_rate_multiplier = 1.0
      }
    },
  )

  // 编辑表单：切回标准模式时清空高峰配置，避免残留随更新请求提交被后端拒绝
  watch(
    () => editForm.subscription_type,
    (newVal) => {
      if (newVal !== 'subscription') {
        editForm.peak_rate_enabled = false
        editForm.peak_start = ''
        editForm.peak_end = ''
        editForm.peak_rate_multiplier = 1.0
      }
    },
  )

  const handleClickOutside = (event: MouseEvent) => {
    const target = event.target as HTMLElement
    if (columnDropdownRef.value && !columnDropdownRef.value.contains(target)) {
      showColumnDropdown.value = false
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
    document.addEventListener('click', handleClickOutside)
  })

  onUnmounted(() => {
    document.removeEventListener('click', handleClickOutside)
  })

  const $ = ui.bindings({
    loadGroups,
    loading,
    t,
    showColumnDropdown,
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
    capacityMap,
    handleEdit,
    duplicatingGroupIds,
    handleDuplicate,
    handleLevelRates,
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
    subscriptionTypeOptions,
    createModelsListState,
    createModelsListSelectedCount,
    selectAllModelsListItems,
    invertModelsListSelection,
    createModelsListLoading,
    moveCreateModelsListItem,
    imagePricingI18nKey,
    getImagePricePlaceholder,
    createImageFinalPricePreview,
    isProfitControlPlatform,
    createWebSearchFinalPricePreview,
    addGroupPricing,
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
    editModelForwarding,
    editModelsListSelectedCount,
    editModelsListLoading,
    moveEditModelsListItem,
    editingGroup,
    editCodexManifestAccountNames,
    editCodexManifestConfig,
    editImageFinalPricePreview,
    editWebSearchFinalPricePreview,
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
    showLevelRatesModal,
    levelRatesGroup,
    showRPMOverridesModal,
    rpmOverridesGroup,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-cf547b76d': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    variant: 'outline',
                    onClick: $.loadGroups,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-admin-groups-view__icon-8' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <div
                  {...ui.dom({
                    'data-s-cf547b76d': '',
                    className: 'views-admin-groups-view__panel-7 filter-toolbar',
                    ref: ctx.attach('columnDropdownRef', columnDropdownRef),
                  })}
                >
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        variant: 'outline',
                        onClick: () => {
                          $.showColumnDropdown = !$.showColumnDropdown
                        },
                        className: 'btn btn-secondary',
                        title: $.t('admin.groups.columnSettings'),
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            name: 'grid',
                            size: 'md',
                            className: 'views-admin-groups-view__icon-2',
                          })}
                        />
                      }
                      {
                        <span data-s-cf547b76d="" className="views-admin-groups-view__text">
                          {ui.text($.t('admin.groups.columnSettings'))}
                        </span>
                      }
                    </LiquidButton>
                  }
                  {$.showColumnDropdown ? (
                    <div
                      data-s-cf547b76d=""
                      className="views-admin-groups-view__panel-8 dropdown dropdown--menu"
                    >
                      {ui.list($.toggleableColumns, (col) => (
                        <LiquidButton
                          key={col.key}
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            onClick: () => {
                              $.toggleColumn(col.key)
                            },
                            className: 'views-admin-groups-view__action dropdown-item',
                          })}
                        >
                          {<span data-s-cf547b76d="">{ui.text(col.label)}</span>}
                          {$.isColumnVisible(col.key) ? (
                            <Icon
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                name: 'check',
                                size: 'sm',
                                className: 'views-admin-groups-view__icon-3',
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
                    'data-s-cf547b76d': '',
                    variant: 'outline',
                    onClick: $.openSortModal,
                    className: 'btn btn-secondary',
                    title: $.t('admin.groups.sortOrder'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        name: 'arrowsUpDown',
                        size: 'md',
                        className: 'views-admin-groups-view__icon-2',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.groups.sortOrder'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    onClick: $.openCreateModal,
                    className: 'btn btn-primary',
                    'data-tour': 'groups-create-btn',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        name: 'plus',
                        size: 'md',
                        className: 'views-admin-groups-view__icon-2',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.groups.createGroup'))}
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
            'data-s-cf547b76d': '',
            slots: {
              filters: () => (
                <div data-s-cf547b76d="" className="toolbar-surface toolbar-row">
                  {
                    <div data-s-cf547b76d="" className="toolbar-group toolbar-group--grow">
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-3">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                name: 'search',
                                size: 'md',
                                className: 'views-admin-groups-view__icon',
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'text',
                                  placeholder: $.t('admin.groups.searchGroups'),
                                  className: 'views-admin-groups-view__field input',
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
                      {
                        <Select
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            options: $.statusOptions,
                            placeholder: $.t('admin.groups.allStatus'),
                            className: 'views-admin-groups-view__field-2',
                            onChange: $.handleFilterChange,
                            modelValue: $.filters.status,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.status = $next
                            },
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            options: $.exclusiveOptions,
                            placeholder: $.t('admin.groups.allGroups'),
                            className: 'views-admin-groups-view__field-3',
                            onChange: $.handleFilterChange,
                            modelValue: $.filters.is_exclusive,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.is_exclusive = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              ),
              table: () => (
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
                      'cell-name': ({ value }: any) => (
                        <span data-s-cf547b76d="" className="views-admin-groups-view__text-2">
                          {ui.text(value)}
                        </span>
                      ),
                      'cell-id': ({ value }: any) => (
                        <span data-s-cf547b76d="" className="views-admin-groups-view__text-3">
                          {'#'}
                          {ui.text(value)}
                        </span>
                      ),
                      'cell-billing_type': ({ row }: any) => (
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-9">
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-35',
                                  row.subscription_type === 'subscription'
                                    ? 'views-admin-groups-view__text-36'
                                    : 'views-admin-groups-view__text-37',
                                ],
                              })}
                            >
                              {ui.text(
                                row.subscription_type === 'subscription'
                                  ? $.t('admin.groups.subscription.subscription')
                                  : $.t('admin.groups.subscription.standard'),
                              )}
                            </span>
                          }
                          {row.subscription_type === 'subscription' ? (
                            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-10">
                              {$.groupLimitPoints(row, 'daily') ||
                              $.groupLimitPoints(row, 'weekly') ||
                              $.groupLimitPoints(row, 'monthly') ? (
                                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-11">
                                  {$.groupLimitPoints(row, 'daily') ? (
                                    <span data-s-cf547b76d="" className="views-admin-groups-view__text-4">
                                      {$.isUsageSummaryPending(row.id) ? (
                                        <span data-s-cf547b76d="" className="views-admin-groups-view__text-5">
                                          {'—'}
                                        </span>
                                      ) : (
                                        <span
                                          {...ui.dom({
                                            'data-s-cf547b76d': '',
                                            className: $.getQuotaUsageClass(
                                              $.usageMap.get(row.id)?.today_cost ?? 0,
                                              $.groupLimitPoints(row, 'daily'),
                                            ),
                                          })}
                                        >
                                          {ui.text($.formatPoints($.usageMap.get(row.id)?.today_cost ?? 0))}
                                        </span>
                                      )}
                                      {
                                        <span data-s-cf547b76d="" className="views-admin-groups-view__text-6">
                                          {' / '}
                                          {ui.text($.formatPoints($.groupLimitPoints(row, 'daily')))}
                                          {'/'}
                                          {ui.text($.t('admin.groups.limitDay'))}
                                        </span>
                                      }
                                    </span>
                                  ) : null}
                                  {$.groupLimitPoints(row, 'daily') &&
                                  ($.groupLimitPoints(row, 'weekly') ||
                                    $.groupLimitPoints(row, 'monthly')) ? (
                                    <span data-s-cf547b76d="" className="views-admin-groups-view__text-7">
                                      {'·'}
                                    </span>
                                  ) : null}
                                  {$.groupLimitPoints(row, 'weekly') ? (
                                    <span data-s-cf547b76d="" className="views-admin-groups-view__text-4">
                                      {ui.text($.formatPoints($.groupLimitPoints(row, 'weekly')))}
                                      {'/'}
                                      {ui.text($.t('admin.groups.limitWeek'))}
                                    </span>
                                  ) : null}
                                  {$.groupLimitPoints(row, 'weekly') && $.groupLimitPoints(row, 'monthly') ? (
                                    <span data-s-cf547b76d="" className="views-admin-groups-view__text-7">
                                      {'·'}
                                    </span>
                                  ) : null}
                                  {$.groupLimitPoints(row, 'monthly') ? (
                                    <span data-s-cf547b76d="" className="views-admin-groups-view__text-4">
                                      {ui.text($.formatPoints($.groupLimitPoints(row, 'monthly')))}
                                      {'/'}
                                      {ui.text($.t('admin.groups.limitMonth'))}
                                    </span>
                                  ) : null}
                                </div>
                              ) : (
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-6">
                                  {ui.text($.t('admin.groups.subscription.noLimit'))}
                                </span>
                              )}
                              {
                                <div data-s-cf547b76d="" className="views-admin-groups-view__text-6">
                                  {ui.text($.t('admin.groups.usageTotal'))}{' '}
                                  {
                                    <span data-s-cf547b76d="" className="views-admin-groups-view__text-8">
                                      {ui.text(
                                        $.isUsageSummaryPending(row.id)
                                          ? '—'
                                          : $.formatPoints($.usageMap.get(row.id)?.total_cost ?? 0),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                            </div>
                          ) : null}
                        </div>
                      ),
                      'cell-rate_multiplier': ({ value }: any) => (
                        <span data-s-cf547b76d="" className="views-admin-groups-view__text-9">
                          {ui.text(value)}
                          {'x'}
                        </span>
                      ),
                      'cell-is_exclusive': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            'data-s-cf547b76d': '',
                            className: ['badge', value ? 'badge-primary' : 'badge-gray'],
                          })}
                        >
                          {ui.text(value ? $.t('admin.groups.exclusive') : $.t('admin.groups.public'))}
                        </span>
                      ),
                      'cell-account_count': ({ row }: any) => (
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-12">
                          {
                            <div data-s-cf547b76d="">
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                                  {ui.text($.t('admin.groups.accountsAvailable'))}
                                </span>
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-11">
                                  {ui.text(row.active_account_count || 0)}
                                </span>
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-12">
                                  {ui.text($.t('admin.groups.accountsUnit'))}
                                </span>
                              }
                            </div>
                          }
                          {row.rate_limited_account_count ? (
                            <div data-s-cf547b76d="">
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                                  {ui.text($.t('admin.groups.accountsRateLimited'))}
                                </span>
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-13">
                                  {ui.text(row.rate_limited_account_count)}
                                </span>
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-12">
                                  {ui.text($.t('admin.groups.accountsUnit'))}
                                </span>
                              }
                            </div>
                          ) : null}
                          {
                            <div data-s-cf547b76d="">
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                                  {ui.text($.t('admin.groups.accountsTotal'))}
                                </span>
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-14">
                                  {ui.text(row.account_count || 0)}
                                </span>
                              }
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-12">
                                  {ui.text($.t('admin.groups.accountsUnit'))}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      ),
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
                          <span data-s-cf547b76d="" className="views-admin-groups-view__text-15">
                            {'—'}
                          </span>
                        ),
                      'cell-usage': ({ row }: any) =>
                        $.isUsageSummaryPending(row.id) ? (
                          <div data-s-cf547b76d="" className="views-admin-groups-view__text-15">
                            {'—'}
                          </div>
                        ) : (
                          <div data-s-cf547b76d="" className="views-admin-groups-view__panel-12">
                            {
                              <div data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                                {
                                  <span data-s-cf547b76d="" className="views-admin-groups-view__text-6">
                                    {ui.text($.t('admin.groups.usageToday'))}
                                  </span>
                                }
                                {
                                  <span data-s-cf547b76d="" className="views-admin-groups-view__text-14">
                                    {ui.text($.formatPoints($.usageMap.get(row.id)?.today_cost ?? 0))}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                                {
                                  <span data-s-cf547b76d="" className="views-admin-groups-view__text-6">
                                    {ui.text($.t('admin.groups.usageYesterday'))}
                                  </span>
                                }
                                {
                                  <span data-s-cf547b76d="" className="views-admin-groups-view__text-14">
                                    {ui.text($.formatPoints($.usageMap.get(row.id)?.yesterday_cost ?? 0))}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div data-s-cf547b76d="" className="views-admin-groups-view__text-10">
                                {
                                  <span data-s-cf547b76d="" className="views-admin-groups-view__text-6">
                                    {ui.text($.t('admin.groups.usageTotal'))}
                                  </span>
                                }
                                {
                                  <span data-s-cf547b76d="" className="views-admin-groups-view__text-14">
                                    {ui.text($.formatPoints($.usageMap.get(row.id)?.total_cost ?? 0))}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        ),
                      'cell-status': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            'data-s-cf547b76d': '',
                            className: ['badge', value === 'active' ? 'badge-success' : 'badge-danger'],
                          })}
                        >
                          {ui.text($.t('admin.accounts.status.' + value))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-13">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleEdit(row)
                                },
                                className: 'views-admin-groups-view__action-2',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'edit', size: 'sm' })} />}
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-16">
                                  {ui.text($.t('common.edit'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                variant: 'ghost',
                                'data-testid': 'group-duplicate',
                                title: $.duplicatingGroupIds.has(row.id)
                                  ? $.t('admin.groups.duplicating')
                                  : $.t('admin.groups.duplicate'),
                                disabled: $.duplicatingGroupIds.has(row.id),
                                onClick: () => {
                                  $.handleDuplicate(row)
                                },
                                className: 'views-admin-groups-view__action-3',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'copy', size: 'sm' })} />}
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-16">
                                  {ui.text(
                                    $.duplicatingGroupIds.has(row.id)
                                      ? $.t('admin.groups.duplicating')
                                      : $.t('admin.groups.duplicate'),
                                  )}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleLevelRates(row)
                                },
                                className: 'views-admin-groups-view__action-5',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'chart', size: 'sm' })} />}
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-16">
                                  {ui.text($.t('admin.groups.levelRates.action'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleRPMOverrides(row)
                                },
                                className: 'views-admin-groups-view__action-6',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'bolt', size: 'sm' })} />}
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-16">
                                  {ui.text($.t('admin.groups.rpmOverrides'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleDelete(row)
                                },
                                className: 'views-admin-groups-view__action-7',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'trash', size: 'sm' })} />}
                              {
                                <span data-s-cf547b76d="" className="views-admin-groups-view__text-16">
                                  {ui.text($.t('common.delete'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                        </div>
                      ),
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
              pagination: () =>
                $.pagination.total > 0 ? (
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
                ) : null,
            },
          })}
        />
      }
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
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-cf547b76d': '',
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'create-group-form',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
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
                    </button>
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
                    <input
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
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.description'))}
                    </label>
                  }
                  {
                    <textarea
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
                    <input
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
                    <input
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
              {
                <ReasoningEffortPolicyFields
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    ref: ctx.attach('createReasoningEffortPolicyRef', createReasoningEffortPolicyRef),
                    idPrefix: 'create-group-reasoning',
                    platform: $.createForm.platform,
                    maxEffort: $.createForm.max_reasoning_effort,
                    onUpdateMaxEffort: ($next: any) => {
                      $.createForm.max_reasoning_effort = $next
                    },
                    overLimit: $.createForm.max_reasoning_effort_over_limit,
                    onUpdateOverLimit: ($next: any) => {
                      $.createForm.max_reasoning_effort_over_limit = $next
                    },
                    mappings: $.createForm.reasoning_effort_mappings,
                    onUpdateMappings: ($next: any) => {
                      $.createForm.reasoning_effort_mappings = $next
                    },
                  })}
                />
              }
              {$.createForm.subscription_type !== 'subscription' ? (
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.createForm.is_exclusive = !$.createForm.is_exclusive
                            },
                            className: [
                              'views-admin-groups-view__action-26',
                              $.createForm.is_exclusive
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-39',
                                  $.createForm.is_exclusive ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
              ) : null}
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-23">
                  {
                    <div data-s-cf547b76d="">
                      {
                        <label data-s-cf547b76d="" className="input-label">
                          {ui.text($.t('admin.groups.subscription.type'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            options: $.subscriptionTypeOptions,
                            modelValue: $.createForm.subscription_type,
                            onUpdateModelValue: ($next: any) => {
                              $.createForm.subscription_type = $next
                            },
                          })}
                        />
                      }
                      {
                        <p data-s-cf547b76d="" className="input-hint">
                          {ui.text($.t('admin.groups.subscription.typeHint'))}
                        </p>
                      }
                    </div>
                  }
                  {$.createForm.subscription_type === 'subscription' ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-24">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="input-label">
                              {ui.text($.t('admin.groups.subscription.dailyLimit'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.t('admin.groups.subscription.noLimit'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.daily_limit_points,
                                  ($next: any) => {
                                    $.createForm.daily_limit_points = $next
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
                              {ui.text($.t('admin.groups.subscription.weeklyLimit'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.t('admin.groups.subscription.noLimit'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.weekly_limit_points,
                                  ($next: any) => {
                                    $.createForm.weekly_limit_points = $next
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
                              {ui.text($.t('admin.groups.subscription.monthlyLimit'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.t('admin.groups.subscription.noLimit'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.monthly_limit_points,
                                  ($next: any) => {
                                    $.createForm.monthly_limit_points = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.createModelsListState.enabled = !$.createModelsListState.enabled
                            },
                            className: [
                              'views-admin-groups-view__action-29',
                              $.createModelsListState.enabled
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-39',
                                  $.createModelsListState.enabled ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                                <input
                                  {...ui.dom(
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
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-25">
                  {
                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-2">
                      {ui.text($.t($.imagePricingI18nKey('title')))}
                    </label>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-6">
                      {ui.text($.t($.imagePricingI18nKey('description')))}
                    </p>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-32">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-3">
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'checkbox',
                                  className: 'views-admin-groups-view__field-5',
                                },
                                ui.control(
                                  'input',
                                  'checkbox',
                                  $.createForm.allow_image_generation,
                                  ($next: any) => {
                                    $.createForm.allow_image_generation = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }{' '}
                          {ui.text($.t($.imagePricingI18nKey('allowImageGeneration')))}
                        </label>
                      }
                      {$.createForm.allow_image_generation ? (
                        <label data-s-cf547b76d="" className="flex items-center gap-2 text-sm">
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'checkbox',
                                  className: 'rounded border-gray-300 text-blue-600',
                                },
                                ui.control(
                                  'input',
                                  'checkbox',
                                  $.createForm.image_count_billing,
                                  ($next: any) => {
                                    $.createForm.image_count_billing = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }{' '}
                          {ui.text($.t('admin.groups.imagePricing.perImageBilling'))}
                        </label>
                      ) : null}
                    </div>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-34">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="input-label">
                              {'1K ($)'}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.001',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.getImagePricePlaceholder('image_price_1k'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.image_price_1k,
                                  ($next: any) => {
                                    $.createForm.image_price_1k = $next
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
                              {'2K ($)'}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.001',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.getImagePricePlaceholder('image_price_2k'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.image_price_2k,
                                  ($next: any) => {
                                    $.createForm.image_price_2k = $next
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
                              {'4K ($)'}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.001',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.getImagePricePlaceholder('image_price_4k'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.image_price_4k,
                                  ($next: any) => {
                                    $.createForm.image_price_4k = $next
                                  },
                                  ['number'],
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
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-7">
                      {ui.text($.t($.imagePricingI18nKey('modeHint')))}
                    </p>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-35">
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-36">
                          {ui.text($.t($.imagePricingI18nKey('finalPricePreview')))}
                        </div>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-37">
                          {ui.list($.createImageFinalPricePreview, (item) => (
                            <div key={item.label} data-s-cf547b76d="">
                              {ui.text(item.label)}
                              {': '}
                              {ui.text(item.value)}
                            </div>
                          ))}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {$.isProfitControlPlatform($.createForm.platform) ? (
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-25">
                  {
                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-3">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-cf547b76d': '',
                              type: 'checkbox',
                              className: 'views-admin-groups-view__field-5',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.createForm.profit_control_enabled,
                              ($next: any) => {
                                $.createForm.profit_control_enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {<span data-s-cf547b76d="">{ui.text($.t('admin.groups.profitControl.enable'))}</span>}
                    </label>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-10">
                      {ui.text(
                        $.createForm.profit_control_enabled
                          ? $.t('admin.groups.profitControl.enabledHint')
                          : $.t('admin.groups.profitControl.disabledHint'),
                      )}
                    </p>
                  }
                  {$.createForm.profit_control_enabled ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-44">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="input-label">
                              {ui.text($.t('admin.groups.profitControl.minMargin'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  max: '99.99',
                                  className: 'input',
                                  placeholder: '0',
                                  title: $.t('admin.groups.profitControl.minMarginHint'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.profit_min_margin_percent,
                                  ($next: any) => {
                                    $.createForm.profit_min_margin_percent = $next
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
                              {ui.text($.t('admin.groups.profitControl.safetyBuffer'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  max: '99.99',
                                  className: 'input',
                                  placeholder: '0',
                                  title: $.t('admin.groups.profitControl.safetyBufferHint'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.createForm.profit_safety_buffer_percent,
                                  ($next: any) => {
                                    $.createForm.profit_safety_buffer_percent = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              ) : null}
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-47">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.webSearchPricing.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="">
                      {
                        <label data-s-cf547b76d="" className="input-label">
                          {ui.text($.t('admin.groups.webSearchPricing.pricePerCall'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-cf547b76d': '',
                              type: 'number',
                              step: '0.001',
                              min: '0',
                              placeholder: '0.01',
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.createForm.web_search_price_per_call,
                              ($next: any) => {
                                $.createForm.web_search_price_per_call = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p data-s-cf547b76d="" className="input-hint">
                          {ui.text($.t('admin.groups.webSearchPricing.pricePerCallHint'))}
                        </p>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-48">
                          {ui.text(
                            $.t('admin.groups.webSearchPricing.finalPricePreview', {
                              price: $.createWebSearchFinalPricePreview,
                            }),
                          )}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-49">
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-50">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <h4 data-s-cf547b76d="" className="views-admin-groups-view__label">
                              {ui.text($.t('admin.groups.modelPricing.title'))}
                            </h4>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-4">
                              {ui.text($.t('admin.groups.modelPricing.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'outline',
                            type: 'button',
                            className: 'btn btn-secondary',
                            onClick: () => {
                              $.addGroupPricing($.createForm.model_pricing)
                            },
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                name: 'plus',
                                size: 'sm',
                                className: 'views-admin-groups-view__icon-5',
                              })}
                            />
                          }
                          {ui.text($.t('admin.groups.modelPricing.add'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-7">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-cf547b76d': '',
                              type: 'checkbox',
                              className: 'views-admin-groups-view__field-7',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.createForm.long_context_pricing_enabled,
                              ($next: any) => {
                                $.createForm.long_context_pricing_enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <span data-s-cf547b76d="">
                          {
                            <span data-s-cf547b76d="" className="views-admin-groups-view__text-22">
                              {ui.text($.t('admin.groups.modelPricing.longContext'))}
                            </span>
                          }
                          {
                            <span data-s-cf547b76d="" className="views-admin-groups-view__text-23">
                              {ui.text($.t('admin.groups.modelPricing.longContextHint'))}
                            </span>
                          }
                        </span>
                      }
                    </label>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-51">
                      {ui.list($.createForm.model_pricing, (entry, index) => (
                        <PricingEntryCard
                          key={index}
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            entry: entry,
                            platform: $.createForm.platform,
                            hideTokenIntervals: true,
                            onUpdate: ($event: any) => {
                              $.createForm.model_pricing[index] = $event
                            },
                            onRemove: () => {
                              $.createForm.model_pricing.splice(index, 1)
                            },
                          })}
                        />
                      ))}
                    </div>
                  }
                </div>
              }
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.toggleLive('create')
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.createForm.allow_live
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.createForm.allow_live ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.createForm.ccs_codex_ws_enabled = !$.createForm.ccs_codex_ws_enabled
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.createForm.ccs_codex_ws_enabled
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.createForm.ccs_codex_ws_enabled
                                    ? 'toggle-thumb--on'
                                    : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.createForm.allow_messages_dispatch = !$.createForm.allow_messages_dispatch
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.createForm.allow_messages_dispatch
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.createForm.allow_messages_dispatch
                                    ? 'toggle-thumb--on'
                                    : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                                        <input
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
                                        <input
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
                                        <input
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
                                                    <input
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
                                                    <input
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
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-71">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.accountFilters.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                              {ui.text($.t('admin.groups.accountFilters.oauthOnly'))}
                            </label>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-13">
                              {ui.text(
                                $.createForm.require_oauth_only
                                  ? $.t('admin.groups.accountFilters.oauthOnlyEnabled')
                                  : $.t('admin.groups.accountFilters.disabled'),
                              )}
                            </p>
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
                              $.createForm.require_oauth_only = !$.createForm.require_oauth_only
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.createForm.require_oauth_only
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.createForm.require_oauth_only ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                              {ui.text($.t('admin.groups.accountFilters.privacySetOnly'))}
                            </label>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-13">
                              {ui.text(
                                $.createForm.require_privacy_set
                                  ? $.t('admin.groups.accountFilters.privacySetOnlyEnabled')
                                  : $.t('admin.groups.accountFilters.disabled'),
                              )}
                            </p>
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
                              $.createForm.require_privacy_set = !$.createForm.require_privacy_set
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.createForm.require_privacy_set
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.createForm.require_privacy_set ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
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
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-cf547b76d': '',
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'edit-group-form',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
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
                    </button>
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
                    <input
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
              {
                <div data-s-cf547b76d="">
                  {
                    <label data-s-cf547b76d="" className="input-label">
                      {ui.text($.t('admin.groups.form.description'))}
                    </label>
                  }
                  {
                    <textarea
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
                    <input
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
                    <input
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
              {
                <ReasoningEffortPolicyFields
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    ref: ctx.attach('editReasoningEffortPolicyRef', editReasoningEffortPolicyRef),
                    idPrefix: 'edit-group-reasoning',
                    platform: $.editForm.platform,
                    maxEffort: $.editForm.max_reasoning_effort,
                    onUpdateMaxEffort: ($next: any) => {
                      $.editForm.max_reasoning_effort = $next
                    },
                    overLimit: $.editForm.max_reasoning_effort_over_limit,
                    onUpdateOverLimit: ($next: any) => {
                      $.editForm.max_reasoning_effort_over_limit = $next
                    },
                    mappings: $.editForm.reasoning_effort_mappings,
                    onUpdateMappings: ($next: any) => {
                      $.editForm.reasoning_effort_mappings = $next
                    },
                  })}
                />
              }
              {$.editForm.subscription_type !== 'subscription' ? (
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.editForm.is_exclusive = !$.editForm.is_exclusive
                            },
                            className: [
                              'views-admin-groups-view__action-26',
                              $.editForm.is_exclusive
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-39',
                                  $.editForm.is_exclusive ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
              ) : null}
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
                    <div data-s-cf547b76d="">
                      {
                        <label data-s-cf547b76d="" className="input-label">
                          {ui.text($.t('admin.groups.subscription.type'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            options: $.subscriptionTypeOptions,
                            disabled: true,
                            modelValue: $.editForm.subscription_type,
                            onUpdateModelValue: ($next: any) => {
                              $.editForm.subscription_type = $next
                            },
                          })}
                        />
                      }
                      {
                        <p data-s-cf547b76d="" className="input-hint">
                          {ui.text($.t('admin.groups.subscription.typeNotEditable'))}
                        </p>
                      }
                    </div>
                  }
                  {$.editForm.subscription_type === 'subscription' ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-24">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="input-label">
                              {ui.text($.t('admin.groups.subscription.dailyLimit'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.t('admin.groups.subscription.noLimit'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.daily_limit_points,
                                  ($next: any) => {
                                    $.editForm.daily_limit_points = $next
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
                              {ui.text($.t('admin.groups.subscription.weeklyLimit'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.t('admin.groups.subscription.noLimit'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.weekly_limit_points,
                                  ($next: any) => {
                                    $.editForm.weekly_limit_points = $next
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
                              {ui.text($.t('admin.groups.subscription.monthlyLimit'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.t('admin.groups.subscription.noLimit'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.monthly_limit_points,
                                  ($next: any) => {
                                    $.editForm.monthly_limit_points = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
              {
                <GroupModelForwardingFields
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    className: 'group-form__section',
                    candidates: $.editModelsListState.items.map((item) => item.id),
                    modelValue: $.editModelForwarding,
                    onUpdateModelValue: ($next: any) => {
                      $.editModelForwarding = $next
                    },
                  })}
                />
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.editModelsListState.enabled = !$.editModelsListState.enabled
                            },
                            className: [
                              'views-admin-groups-view__action-29',
                              $.editModelsListState.enabled
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-39',
                                  $.editModelsListState.enabled ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                                <input
                                  {...ui.dom(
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
              {$.editingGroup ? (
                <CodexManifestAccountsField
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    ref: ctx.attach('editCodexManifestRef', editCodexManifestRef),
                    groupId: $.editingGroup.id,
                    accountNames: $.editCodexManifestAccountNames,
                    modelValue: $.editCodexManifestConfig,
                    onUpdateModelValue: ($next: any) => {
                      $.editCodexManifestConfig = $next
                    },
                  })}
                />
              ) : null}
              {
                <div data-s-cf547b76d="" className="group-form__section">
                  {
                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-2">
                      {ui.text($.t($.imagePricingI18nKey('title')))}
                    </label>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-6">
                      {ui.text($.t($.imagePricingI18nKey('description')))}
                    </p>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-32">
                      {
                        <label data-s-cf547b76d="" className="views-admin-groups-view__label-3">
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'checkbox',
                                  className: 'views-admin-groups-view__field-5',
                                },
                                ui.control(
                                  'input',
                                  'checkbox',
                                  $.editForm.allow_image_generation,
                                  ($next: any) => {
                                    $.editForm.allow_image_generation = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }{' '}
                          {ui.text($.t($.imagePricingI18nKey('allowImageGeneration')))}
                        </label>
                      }
                      {$.editForm.allow_image_generation ? (
                        <label data-s-cf547b76d="" className="flex items-center gap-2 text-sm">
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'checkbox',
                                  className: 'rounded border-gray-300 text-blue-600',
                                },
                                ui.control(
                                  'input',
                                  'checkbox',
                                  $.editForm.image_count_billing,
                                  ($next: any) => {
                                    $.editForm.image_count_billing = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }{' '}
                          {ui.text($.t('admin.groups.imagePricing.perImageBilling'))}
                        </label>
                      ) : null}
                    </div>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-34">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="input-label">
                              {'1K ($)'}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.001',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.getImagePricePlaceholder('image_price_1k'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.image_price_1k,
                                  ($next: any) => {
                                    $.editForm.image_price_1k = $next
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
                              {'2K ($)'}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.001',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.getImagePricePlaceholder('image_price_2k'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.image_price_2k,
                                  ($next: any) => {
                                    $.editForm.image_price_2k = $next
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
                              {'4K ($)'}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.001',
                                  min: '0',
                                  className: 'input',
                                  placeholder: $.getImagePricePlaceholder('image_price_4k'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.image_price_4k,
                                  ($next: any) => {
                                    $.editForm.image_price_4k = $next
                                  },
                                  ['number'],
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
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-7">
                      {ui.text($.t($.imagePricingI18nKey('modeHint')))}
                    </p>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-35">
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-36">
                          {ui.text($.t($.imagePricingI18nKey('finalPricePreview')))}
                        </div>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-37">
                          {ui.list($.editImageFinalPricePreview, (item) => (
                            <div key={item.label} data-s-cf547b76d="">
                              {ui.text(item.label)}
                              {': '}
                              {ui.text(item.value)}
                            </div>
                          ))}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {$.isProfitControlPlatform($.editForm.platform) ? (
                <div data-s-cf547b76d="" className="group-form__section">
                  {
                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-3">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-cf547b76d': '',
                              type: 'checkbox',
                              className: 'views-admin-groups-view__field-5',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.editForm.profit_control_enabled,
                              ($next: any) => {
                                $.editForm.profit_control_enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {<span data-s-cf547b76d="">{ui.text($.t('admin.groups.profitControl.enable'))}</span>}
                    </label>
                  }
                  {
                    <p data-s-cf547b76d="" className="views-admin-groups-view__description-10">
                      {ui.text(
                        $.editForm.profit_control_enabled
                          ? $.t('admin.groups.profitControl.enabledHint')
                          : $.t('admin.groups.profitControl.disabledHint'),
                      )}
                    </p>
                  }
                  {$.editForm.profit_control_enabled ? (
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-44">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="input-label">
                              {ui.text($.t('admin.groups.profitControl.minMargin'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  max: '99.99',
                                  className: 'input',
                                  placeholder: '0',
                                  title: $.t('admin.groups.profitControl.minMarginHint'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.profit_min_margin_percent,
                                  ($next: any) => {
                                    $.editForm.profit_min_margin_percent = $next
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
                              {ui.text($.t('admin.groups.profitControl.safetyBuffer'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-cf547b76d': '',
                                  type: 'number',
                                  step: '0.01',
                                  min: '0',
                                  max: '99.99',
                                  className: 'input',
                                  placeholder: '0',
                                  title: $.t('admin.groups.profitControl.safetyBufferHint'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.editForm.profit_safety_buffer_percent,
                                  ($next: any) => {
                                    $.editForm.profit_safety_buffer_percent = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              ) : null}
              {
                <div data-s-cf547b76d="" className="group-form__section">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.webSearchPricing.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="">
                      {
                        <label data-s-cf547b76d="" className="input-label">
                          {ui.text($.t('admin.groups.webSearchPricing.pricePerCall'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-cf547b76d': '',
                              type: 'number',
                              step: '0.001',
                              min: '0',
                              placeholder: '0.01',
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.editForm.web_search_price_per_call,
                              ($next: any) => {
                                $.editForm.web_search_price_per_call = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p data-s-cf547b76d="" className="input-hint">
                          {ui.text($.t('admin.groups.webSearchPricing.pricePerCallHint'))}
                        </p>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-48">
                          {ui.text(
                            $.t('admin.groups.webSearchPricing.finalPricePreview', {
                              price: $.editWebSearchFinalPricePreview,
                            }),
                          )}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-49">
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-50">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <h4 data-s-cf547b76d="" className="views-admin-groups-view__label">
                              {ui.text($.t('admin.groups.modelPricing.title'))}
                            </h4>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-4">
                              {ui.text($.t('admin.groups.modelPricing.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'outline',
                            type: 'button',
                            className: 'btn btn-secondary',
                            onClick: () => {
                              $.addGroupPricing($.editForm.model_pricing)
                            },
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-cf547b76d': '',
                                name: 'plus',
                                size: 'sm',
                                className: 'views-admin-groups-view__icon-5',
                              })}
                            />
                          }
                          {ui.text($.t('admin.groups.modelPricing.add'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <label data-s-cf547b76d="" className="views-admin-groups-view__label-7">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-cf547b76d': '',
                              type: 'checkbox',
                              className: 'views-admin-groups-view__field-7',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.editForm.long_context_pricing_enabled,
                              ($next: any) => {
                                $.editForm.long_context_pricing_enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <span data-s-cf547b76d="">
                          {
                            <span data-s-cf547b76d="" className="views-admin-groups-view__text-22">
                              {ui.text($.t('admin.groups.modelPricing.longContext'))}
                            </span>
                          }
                          {
                            <span data-s-cf547b76d="" className="views-admin-groups-view__text-23">
                              {ui.text($.t('admin.groups.modelPricing.longContextHint'))}
                            </span>
                          }
                        </span>
                      }
                    </label>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-51">
                      {ui.list($.editForm.model_pricing, (entry, index) => (
                        <PricingEntryCard
                          key={index}
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            entry: entry,
                            platform: $.editForm.platform,
                            hideTokenIntervals: true,
                            onUpdate: ($event: any) => {
                              $.editForm.model_pricing[index] = $event
                            },
                            onRemove: () => {
                              $.editForm.model_pricing.splice(index, 1)
                            },
                          })}
                        />
                      ))}
                    </div>
                  }
                </div>
              }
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.toggleLive('edit')
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.editForm.allow_live
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.editForm.allow_live ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.editForm.ccs_codex_ws_enabled = !$.editForm.ccs_codex_ws_enabled
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.editForm.ccs_codex_ws_enabled
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.editForm.ccs_codex_ws_enabled ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.editForm.allow_messages_dispatch = !$.editForm.allow_messages_dispatch
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.editForm.allow_messages_dispatch
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.editForm.allow_messages_dispatch
                                    ? 'toggle-thumb--on'
                                    : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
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
                                        <input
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
                                        <input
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
                                        <input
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
                                                    <input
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
                                                    <input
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
              {
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-71">
                  {
                    <h4 data-s-cf547b76d="" className="views-admin-groups-view__heading">
                      {ui.text($.t('admin.groups.accountFilters.title'))}
                    </h4>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                              {ui.text($.t('admin.groups.accountFilters.oauthOnly'))}
                            </label>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-13">
                              {ui.text(
                                $.editForm.require_oauth_only
                                  ? $.t('admin.groups.accountFilters.oauthOnlyEnabled')
                                  : $.t('admin.groups.accountFilters.disabled'),
                              )}
                            </p>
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
                              $.editForm.require_oauth_only = !$.editForm.require_oauth_only
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.editForm.require_oauth_only
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.editForm.require_oauth_only ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <div data-s-cf547b76d="" className="views-admin-groups-view__panel-53">
                      {
                        <div data-s-cf547b76d="">
                          {
                            <label data-s-cf547b76d="" className="views-admin-groups-view__label-8">
                              {ui.text($.t('admin.groups.accountFilters.privacySetOnly'))}
                            </label>
                          }
                          {
                            <p data-s-cf547b76d="" className="views-admin-groups-view__description-13">
                              {ui.text(
                                $.editForm.require_privacy_set
                                  ? $.t('admin.groups.accountFilters.privacySetOnlyEnabled')
                                  : $.t('admin.groups.accountFilters.disabled'),
                              )}
                            </p>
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
                              $.editForm.require_privacy_set = !$.editForm.require_privacy_set
                            },
                            className: [
                              'views-admin-groups-view__action-12',
                              $.editForm.require_privacy_set
                                ? 'views-admin-groups-view__action-27'
                                : 'views-admin-groups-view__action-28',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-cf547b76d': '',
                                className: [
                                  'views-admin-groups-view__text-24',
                                  $.editForm.require_privacy_set ? 'toggle-thumb--on' : 'toggle-thumb--off',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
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
                <div data-s-cf547b76d="" className="views-admin-groups-view__panel-78">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        variant: 'outline',
                        onClick: $.closeSortModal,
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-cf547b76d': '',
                        'aria-busy': $.sortSubmitting,
                        onClick: $.saveSortOrder,
                        disabled: $.sortSubmitting,
                        className: 'btn btn-primary',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-cf547b76d': '',
                            loading: $.sortSubmitting,
                            loadingText: $.t('common.saving'),
                          })}
                        >
                          {ui.text($.t('common.save'))}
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
            <div data-s-cf547b76d="" className="views-admin-groups-view__panel-80">
              {
                <p data-s-cf547b76d="" className="views-admin-groups-view__text-19">
                  {ui.text($.t('admin.groups.sortOrderHint'))}
                </p>
              }
              {
                <SortableList
                  {...ui.props({
                    'data-s-cf547b76d': '',
                    animation: 200,
                    className: 'views-admin-groups-view__panel-45',
                    modelValue: $.sortableGroups,
                    onUpdateModelValue: ($next: any) => {
                      $.sortableGroups = $next
                    },
                  })}
                >
                  {ui.list($.sortableGroups, (group) => (
                    <div key={group.id} data-s-cf547b76d="" className="views-admin-groups-view__panel-81">
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-82">
                          {<Icon {...ui.props({ 'data-s-cf547b76d': '', name: 'menu', size: 'md' })} />}
                        </div>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-83">
                          {
                            <div data-s-cf547b76d="" className="views-admin-groups-view__text-2">
                              {ui.text(group.name)}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-cf547b76d="" className="views-admin-groups-view__panel-84">
                          {'#'}
                          {ui.text(group.id)}
                        </div>
                      }
                    </div>
                  ))}
                </SortableList>
              }
            </div>
          }
        </BaseDialog>
      }
      {
        <GroupLevelRatesModal
          {...ui.props({
            'data-s-cf547b76d': '',
            show: $.showLevelRatesModal,
            group: $.levelRatesGroup,
            onClose: () => {
              $.showLevelRatesModal = false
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
