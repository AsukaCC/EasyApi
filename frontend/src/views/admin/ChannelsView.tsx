import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { adminAPI } from '@/api/admin'
import type {
  Channel,
  ChannelModelPricing,
  CreateChannelRequest,
  UpdateChannelRequest,
  AccountStatsPricingRule,
} from '@/api/admin/channels'
import type { PricingFormEntry } from '@/components/admin/channel/types'
import {
  apiIntervalsToForm,
  apiTimePricingToForm,
  createDefaultTimePricingForm,
  findModelConflict,
  formIntervalsToAPI,
  formReasoningEffortMultipliersToAPI,
  formTimePricingToAPI,
  mTokToPerToken,
  perTokenToMTok,
  validateIntervals,
  validateReasoningEffortMultipliers,
  validateTimePricing,
} from '@/components/admin/channel/types'
import type { AdminGroup, GroupPlatform } from '@/types'
import type { Column } from '@/components/common/types'
import { platformTextClass, platformBadgeLightClass } from '@/utils/platformColors'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import EmptyState from '@/components/common/EmptyState'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import PlatformIcon from '@/components/common/PlatformIcon'
import Toggle from '@/components/common/Toggle'
import PricingEntryCard from '@/components/admin/channel/PricingEntryCard'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { useKeyedDebouncedSearch } from '@/composables/useKeyedDebouncedSearch'
import './ChannelsView.css'

import * as ui from '@/ui/view'

export default ui.view('ChannelsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  // Web Search global enabled state (loaded once on mount)
  // Platforms that support the account-level Web Search emulation toggle
  // (must stay in sync with the backend account-level whitelist in
  // backend/internal/service/account.go webSearchEmulationPlatformEnabled).
  // Both the rendering and the submit path use this set, so a platform added to
  // the backend whitelist automatically becomes configurable here.
  const WEB_SEARCH_EMULATION_PLATFORMS: ReadonlySet<string> = new Set(['openai'])

  const webSearchGlobalEnabled = ref(false)
  async function loadWebSearchGlobalState() {
    try {
      const cfg = await adminAPI.settings.getWebSearchEmulationConfig()
      webSearchGlobalEnabled.value = cfg?.enabled === true && (cfg?.providers?.length ?? 0) > 0
    } catch (err: unknown) {
      console.warn('Failed to load web search global state:', err)
      webSearchGlobalEnabled.value = false
    }
  }

  // ── Form-level pricing rule type (per-platform) ──
  interface FormPricingRule {
    name: string
    group_ids: string[]
    account_ids: string[]
    pricing: PricingFormEntry[]
  }

  // ── Platform Section type ──
  interface PlatformSection {
    platform: GroupPlatform
    enabled: boolean
    collapsed: boolean
    group_ids: string[]
    model_mapping: Record<string, string>
    model_pricing: PricingFormEntry[]
    web_search_emulation: boolean
    codex_image_generation_bridge: boolean
    bedrock_cc_compat: boolean
    account_stats_pricing_rules: FormPricingRule[]
  }

  // ── Table columns ──
  const columns = computed<Column[]>(() => [
    { key: 'name', label: t('admin.channels.columns.name', 'Name'), sortable: true },
    { key: 'description', label: t('admin.channels.columns.description', 'Description'), sortable: false },
    { key: 'status', label: t('admin.channels.columns.status', 'Status'), sortable: true },
    { key: 'group_count', label: t('admin.channels.columns.groups', 'Groups'), sortable: false },
    { key: 'pricing_count', label: t('admin.channels.columns.pricing', 'Pricing'), sortable: false },
    { key: 'created_at', label: t('admin.channels.columns.createdAt', 'Created'), sortable: true },
    { key: 'actions', label: t('admin.channels.columns.actions', 'Actions'), sortable: false },
  ])

  const statusFilterOptions = computed(() => [
    { value: '', label: t('admin.channels.allStatus', 'All Status') },
    { value: 'active', label: t('admin.channels.statusActive', 'Active') },
    { value: 'disabled', label: t('admin.channels.statusDisabled', 'Disabled') },
  ])

  const statusEditOptions = computed(() => [
    { value: 'active', label: t('admin.channels.statusActive', 'Active') },
    { value: 'disabled', label: t('admin.channels.statusDisabled', 'Disabled') },
  ])

  const billingModelSourceOptions = computed(() => [
    {
      value: 'channel_mapped',
      label: t('admin.channels.form.billingModelSourceChannelMapped', 'Bill by channel-mapped model'),
    },
    {
      value: 'requested',
      label: t('admin.channels.form.billingModelSourceRequested', 'Bill by requested model'),
    },
    {
      value: 'upstream',
      label: t('admin.channels.form.billingModelSourceUpstream', 'Bill by final upstream model'),
    },
    {
      value: 'response_model',
      label: t('admin.channels.form.billingModelSourceResponse', 'Bill by upstream response model'),
    },
  ])

  // ── State ──
  const channels = ref<Channel[]>([])
  const loading = ref(true)
  const searchQuery = ref('')
  const filters = reactive({ status: '' })
  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
  })
  const sortState = reactive({
    sort_by: 'created_at',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  // Dialog state
  const showDialog = ref(false)
  const editingChannel = ref<Channel | null>(null)
  const submitting = ref(false)
  const showDeleteDialog = ref(false)
  const deletingChannel = ref<Channel | null>(null)
  const activeTab = ref<string>('basic')

  // Groups
  const allGroups = ref<AdminGroup[]>([])
  const groupsLoading = ref(false)

  // All channels for group-conflict detection (independent of current page)
  const allChannelsForConflict = ref<Channel[]>([])

  // Form data
  const form = reactive({
    name: '',
    description: '',
    status: 'active',
    restrict_models: false,
    billing_model_source: 'channel_mapped' as string,
    platforms: [] as PlatformSection[],
    apply_pricing_to_account_stats: false,
  })

  let abortController: AbortController | null = null

  // ── Platform config ──
  const platformOrder: GroupPlatform[] = ['openai']

  // ── Helpers ──
  function formatDate(value: string): string {
    if (!value) return '-'
    return formatDateWithOptions(
      new Date(value),
      { year: 'numeric', month: '2-digit', day: '2-digit' },
      undefined,
    )
  }

  // ── Platform section helpers ──
  const activePlatforms = computed(() => form.platforms.filter((s) => s.enabled).map((s) => s.platform))

  function addPlatformSection(platform: GroupPlatform) {
    form.platforms.push({
      platform,
      enabled: true,
      collapsed: false,
      group_ids: [],
      model_mapping: {},
      model_pricing: [],
      web_search_emulation: false,
      codex_image_generation_bridge: false,
      bedrock_cc_compat: false,
      account_stats_pricing_rules: [],
    })
  }

  function togglePlatform(platform: GroupPlatform) {
    const section = form.platforms.find((s) => s.platform === platform)
    if (section) {
      section.enabled = !section.enabled
      if (!section.enabled && activeTab.value === platform) {
        activeTab.value = 'basic'
      }
    } else {
      addPlatformSection(platform)
    }
  }

  function getGroupsForPlatform(platform: GroupPlatform): AdminGroup[] {
    return allGroups.value.filter((g) => g.platform === platform)
  }

  // ── Group helpers ──
  const groupToChannelMap = computed(() => {
    const map = new Map<string, Channel>()
    for (const ch of allChannelsForConflict.value) {
      if (editingChannel.value && ch.id === editingChannel.value.id) continue
      for (const gid of ch.group_ids || []) {
        map.set(gid, ch)
      }
    }
    return map
  })

  function isGroupInOtherChannel(groupId: string, _platform: string): boolean {
    return groupToChannelMap.value.has(groupId)
  }

  function getGroupChannelName(groupId: string): string {
    return groupToChannelMap.value.get(groupId)?.name || ''
  }

  function getGroupInOtherChannelLabel(groupId: string): string {
    const name = getGroupChannelName(groupId)
    return t('admin.channels.form.inOtherChannel', { name }, `In "${name}"`)
  }

  const deleteConfirmMessage = computed(() => {
    const name = deletingChannel.value?.name || ''
    return t(
      'admin.channels.deleteConfirm',
      { name },
      `Are you sure you want to delete channel "${name}"? This action cannot be undone.`,
    )
  })

  function toggleGroupInSection(sectionIdx: number, groupId: string) {
    const section = form.platforms[sectionIdx]
    const idx = section.group_ids.indexOf(groupId)
    if (idx >= 0) {
      section.group_ids.splice(idx, 1)
    } else {
      section.group_ids.push(groupId)
    }
  }

  // ── Pricing helpers ──
  function addPricingEntry(sectionIdx: number) {
    form.platforms[sectionIdx].model_pricing.push({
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
  }

  const syncingPlatform = ref<string | null>(null)

  async function syncLatestModels(sectionIdx: number) {
    const platform = form.platforms[sectionIdx].platform
    if (syncingPlatform.value) return
    syncingPlatform.value = platform
    try {
      const result = await adminAPI.channels.syncPricingModels(platform)
      // Collect all model names already present in this platform's pricing entries
      const existingModels = new Set<string>()
      for (const entry of form.platforms[sectionIdx].model_pricing) {
        for (const m of entry.models) existingModels.add(m)
      }
      const newModels = result.models.filter((m) => !existingModels.has(m))
      if (newModels.length === 0) {
        appStore.showSuccess(t('admin.channels.form.syncModelsAlreadyUpToDate'))
        return
      }
      // Add new models as a single new pricing entry (user fills in prices)
      form.platforms[sectionIdx].model_pricing.push({
        models: newModels,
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
      appStore.showSuccess(t('admin.channels.form.syncModelsSuccess', { count: newModels.length }))
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('admin.channels.form.syncModelsError')))
    } finally {
      syncingPlatform.value = null
    }
  }

  function updatePricingEntry(sectionIdx: number, idx: number, updated: PricingFormEntry) {
    form.platforms[sectionIdx].model_pricing.splice(idx, 1, updated)
  }

  function removePricingEntry(sectionIdx: number, idx: number) {
    form.platforms[sectionIdx].model_pricing.splice(idx, 1)
  }

  // ── Model Mapping helpers ──
  function addMappingEntry(sectionIdx: number) {
    const mapping = form.platforms[sectionIdx].model_mapping
    let key = ''
    let i = 1
    while (key === '' || key in mapping) {
      key = `model-${i}`
      i++
    }
    mapping[key] = ''
  }

  function removeMappingEntry(sectionIdx: number, key: string) {
    delete form.platforms[sectionIdx].model_mapping[key]
  }

  function renameMappingKey(sectionIdx: number, oldKey: string, newKey: string) {
    newKey = newKey.trim()
    if (!newKey || newKey === oldKey) return
    const mapping = form.platforms[sectionIdx].model_mapping
    if (newKey in mapping) return
    const value = mapping[oldKey]
    delete mapping[oldKey]
    mapping[newKey] = value
  }

  // ── Account Stats Pricing helpers ──
  function addAccountStatsRule(sectionIdx: number) {
    form.platforms[sectionIdx].account_stats_pricing_rules.push({
      name: '',
      group_ids: [],
      account_ids: [],
      pricing: [],
    })
  }

  function addRulePricingEntry(sectionIdx: number, ruleIndex: number) {
    form.platforms[sectionIdx].account_stats_pricing_rules[ruleIndex].pricing.push({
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
  }

  function removeAccountStatsRule(sectionIdx: number, ruleIndex: number) {
    form.platforms[sectionIdx].account_stats_pricing_rules.splice(ruleIndex, 1)
    // Clear all search state since indices shift after removal
    ruleAccountSearchRunner.clearAll()
    clearAllRuleAccountSearchState()
  }

  function removeRulePricingEntry(sectionIdx: number, ruleIndex: number, pricingIndex: number) {
    form.platforms[sectionIdx].account_stats_pricing_rules[ruleIndex].pricing.splice(pricingIndex, 1)
  }

  function getGroupNameById(groupId: string): string {
    const group = allGroups.value.find((g) => g.id === groupId)
    return group ? group.name : `#${groupId}`
  }

  // ── Account search for pricing rules ──
  interface SimpleAccount {
    id: string
    name: string
    platform: string
  }

  const ruleAccountSearchKeyword = ref<Record<string, string>>({})
  const ruleAccountSearchResults = ref<Record<string, SimpleAccount[]>>({})
  const showRuleAccountDropdown = ref<Record<string, boolean>>({})
  // Cache: account ID → name, populated when search results are selected
  const ruleAccountNameCache = ref<Record<string, string>>({})

  const ruleAccountSearchRunner = useKeyedDebouncedSearch<SimpleAccount[]>({
    delay: 300,
    search: async (keyword, { key, signal }) => {
      const platform = key.split('-')[0]
      const res = await adminAPI.accounts.list(1, 20, { platform, search: keyword }, { signal })
      return res.items.map((a) => ({ id: a.id, name: a.name, platform: a.platform }))
    },
    onSuccess: (key, result) => {
      ruleAccountSearchResults.value[key] = result
    },
    onError: (key) => {
      ruleAccountSearchResults.value[key] = []
    },
  })

  function onRuleAccountSearchInput(platform: string, ruleIndex: number) {
    const key = `${platform}-${ruleIndex}`
    showRuleAccountDropdown.value[key] = true
    ruleAccountSearchRunner.trigger(key, ruleAccountSearchKeyword.value[key] || '')
  }

  function onRuleAccountSearchFocus(platform: string, ruleIndex: number) {
    const key = `${platform}-${ruleIndex}`
    showRuleAccountDropdown.value[key] = true
    if (!ruleAccountSearchResults.value[key]?.length) {
      ruleAccountSearchRunner.trigger(key, ruleAccountSearchKeyword.value[key] || '')
    }
  }

  function selectRuleAccount(
    rule: { account_ids: string[] },
    account: SimpleAccount,
    platform: string,
    ruleIndex: number,
  ) {
    if (!rule.account_ids.includes(account.id)) {
      rule.account_ids.push(account.id)
      ruleAccountNameCache.value[account.id] = account.name
    }
    const key = `${platform}-${ruleIndex}`
    ruleAccountSearchKeyword.value[key] = ''
    showRuleAccountDropdown.value[key] = false
  }

  function removeRuleAccount(rule: { account_ids: string[] }, accountId: string) {
    const idx = rule.account_ids.indexOf(accountId)
    if (idx !== -1) rule.account_ids.splice(idx, 1)
  }

  function getRuleAccountLabel(accountId: string): string {
    const name = ruleAccountNameCache.value[accountId]
    return name ? `${name} #${accountId}` : `#${accountId}`
  }

  function handleRuleAccountClickOutside(event: MouseEvent) {
    const target = event.target as HTMLElement
    if (!target.closest('.rule-account-search-container')) {
      Object.keys(showRuleAccountDropdown.value).forEach((key) => {
        showRuleAccountDropdown.value[key] = false
      })
    }
  }

  function clearAllRuleAccountSearchState() {
    ruleAccountSearchKeyword.value = {}
    ruleAccountSearchResults.value = {}
    showRuleAccountDropdown.value = {}
  }

  function accountStatsRulesToAPI(): AccountStatsPricingRule[] {
    const rules: AccountStatsPricingRule[] = []
    for (const section of form.platforms) {
      if (!section.enabled) continue
      for (const rule of section.account_stats_pricing_rules) {
        rules.push({
          name: rule.name,
          group_ids: rule.group_ids,
          account_ids: rule.account_ids,
          pricing: rule.pricing
            .filter((p) => p.models.length > 0)
            .map((p) => ({
              platform: section.platform,
              models: p.models,
              billing_mode: p.billing_mode,
              input_price: mTokToPerToken(p.input_price),
              output_price: mTokToPerToken(p.output_price),
              cache_write_price: mTokToPerToken(p.cache_write_price),
              cache_write_1h_price: mTokToPerToken(p.cache_write_1h_price),
              cache_write_12h_price: mTokToPerToken(p.cache_write_12h_price),
              cache_read_price: mTokToPerToken(p.cache_read_price),
              reasoning_effort_multipliers: formReasoningEffortMultipliersToAPI(
                p.reasoning_effort_multipliers,
              ),
              image_input_price: mTokToPerToken(p.image_input_price),
              image_cache_read_price: mTokToPerToken(p.image_cache_read_price),
              image_output_price: mTokToPerToken(p.image_output_price),
              per_request_price:
                p.per_request_price != null && p.per_request_price !== ''
                  ? Number(p.per_request_price)
                  : null,
              intervals: formIntervalsToAPI(p.intervals || []),
              time_pricing: null,
            })),
        })
      }
    }
    return rules
  }

  // ── Form ↔ API conversion ──
  function formToAPI(): {
    group_ids: string[]
    model_pricing: ChannelModelPricing[]
    model_mapping: Record<string, Record<string, string>>
    features_config: Record<string, unknown>
  } {
    const group_ids: string[] = []
    const model_pricing: ChannelModelPricing[] = []
    const model_mapping: Record<string, Record<string, string>> = {}
    // Preserve existing features_config fields not managed by the form
    const featuresConfig: Record<string, unknown> = editingChannel.value?.features_config
      ? { ...editingChannel.value.features_config }
      : {}

    for (const section of form.platforms) {
      if (!section.enabled) continue
      group_ids.push(...section.group_ids)

      // Model mapping per platform
      if (Object.keys(section.model_mapping).length > 0) {
        model_mapping[section.platform] = { ...section.model_mapping }
      }

      // Model pricing with platform tag
      for (const entry of section.model_pricing) {
        if (entry.models.length === 0) continue
        model_pricing.push({
          platform: section.platform,
          models: entry.models,
          billing_mode: entry.billing_mode,
          input_price: mTokToPerToken(entry.input_price),
          output_price: mTokToPerToken(entry.output_price),
          cache_write_price: mTokToPerToken(entry.cache_write_price),
          cache_write_1h_price: mTokToPerToken(entry.cache_write_1h_price),
          cache_write_12h_price: mTokToPerToken(entry.cache_write_12h_price),
          cache_read_price: mTokToPerToken(entry.cache_read_price),
          reasoning_effort_multipliers: formReasoningEffortMultipliersToAPI(
            entry.reasoning_effort_multipliers,
          ),
          image_input_price: mTokToPerToken(entry.image_input_price),
          image_cache_read_price: mTokToPerToken(entry.image_cache_read_price),
          image_output_price: mTokToPerToken(entry.image_output_price),
          per_request_price:
            entry.per_request_price != null && entry.per_request_price !== ''
              ? Number(entry.per_request_price)
              : null,
          intervals: formIntervalsToAPI(entry.intervals || []),
          time_pricing: formTimePricingToAPI(entry.time_pricing),
        })
      }
    }
    const uniqueGroupIds = Array.from(new Set(group_ids))

    // Collect web_search_emulation（whitelist platforms only: the UI is the single
    // source of truth, so every whitelisted section is written explicitly — false
    // included — to avoid leaving a stale `true` behind for disabled sections）.
    const wsEmulation: Record<string, boolean> = {}
    for (const section of form.platforms) {
      if (!WEB_SEARCH_EMULATION_PLATFORMS.has(section.platform)) continue
      wsEmulation[section.platform] = section.enabled ? !!section.web_search_emulation : false
    }
    if (Object.keys(wsEmulation).length > 0) {
      featuresConfig.web_search_emulation = wsEmulation
    } else {
      delete featuresConfig.web_search_emulation
    }

    const codexImageGenerationBridge: Record<string, boolean> = {}
    for (const section of form.platforms) {
      if (!section.enabled) continue
      if (section.platform === 'openai') {
        codexImageGenerationBridge[section.platform] = !!section.codex_image_generation_bridge
      }
    }
    if (Object.keys(codexImageGenerationBridge).length > 0) {
      featuresConfig.codex_image_generation_bridge = codexImageGenerationBridge
    } else {
      delete featuresConfig.codex_image_generation_bridge
    }

    // The backend reads a channel-level boolean; send false explicitly to clear it on update.
    featuresConfig.bedrock_cc_compat = form.platforms.some(
      (section) => section.enabled && section.platform === 'anthropic' && section.bedrock_cc_compat,
    )

    return { group_ids: uniqueGroupIds, model_pricing, model_mapping, features_config: featuresConfig }
  }

  function apiToForm(channel: Channel): PlatformSection[] {
    // Build a map: groupID → platform
    const groupPlatformMap = new Map<string, GroupPlatform>()
    for (const g of allGroups.value) {
      groupPlatformMap.set(g.id, g.platform)
    }

    // Determine which platforms are active (from groups + pricing + mapping)
    const activePlatforms = new Set<GroupPlatform>()
    for (const gid of channel.group_ids || []) {
      const p = groupPlatformMap.get(gid)
      if (p === 'openai') {
        activePlatforms.add(p)
      }
    }
    for (const p of channel.model_pricing || []) {
      if (p.platform) activePlatforms.add(p.platform as GroupPlatform)
    }
    for (const p of Object.keys(channel.model_mapping || {})) {
      if (platformOrder.includes(p as GroupPlatform)) activePlatforms.add(p as GroupPlatform)
    }

    // Build sections in platform order
    const sections: PlatformSection[] = []
    for (const platform of platformOrder) {
      if (!activePlatforms.has(platform)) continue

      const groupIds = (channel.group_ids || []).filter((gid) => {
        const groupPlatform = groupPlatformMap.get(gid)
        return groupPlatform === platform
      })
      const mapping = (channel.model_mapping || {})[platform] || {}
      const pricing = (channel.model_pricing || [])
        .filter((p) => (p.platform || 'openai') === platform)
        .map(
          (p) =>
            ({
              models: p.models || [],
              billing_mode: p.billing_mode,
              input_price: perTokenToMTok(p.input_price),
              output_price: perTokenToMTok(p.output_price),
              cache_write_price: perTokenToMTok(p.cache_write_price),
              cache_write_1h_price: perTokenToMTok(p.cache_write_1h_price),
              cache_write_12h_price: perTokenToMTok(p.cache_write_12h_price),
              cache_read_price: perTokenToMTok(p.cache_read_price),
              reasoning_effort_multipliers: p.reasoning_effort_multipliers,
              image_input_price: perTokenToMTok(p.image_input_price),
              image_cache_read_price: perTokenToMTok(p.image_cache_read_price),
              image_output_price: perTokenToMTok(p.image_output_price),
              per_request_price: p.per_request_price,
              intervals: apiIntervalsToForm(p.intervals || []),
              time_pricing: apiTimePricingToForm(p.time_pricing),
            }) as PricingFormEntry,
        )

      // Read web_search_emulation from features_config
      const fc = channel.features_config
      const wsEmulation = fc?.web_search_emulation as Record<string, boolean> | undefined
      const webSearchEnabled = wsEmulation?.[platform] === true
      const codexImageGenerationBridge = fc?.codex_image_generation_bridge as
        Record<string, boolean> | undefined
      const codexImageGenerationBridgeEnabled = codexImageGenerationBridge?.[platform] === true
      const bedrockCCCompatEnabled = fc?.bedrock_cc_compat === true

      sections.push({
        platform,
        enabled: true,
        collapsed: false,
        group_ids: groupIds,
        model_mapping: { ...mapping },
        model_pricing: pricing,
        web_search_emulation: webSearchEnabled,
        codex_image_generation_bridge: codexImageGenerationBridgeEnabled,
        bedrock_cc_compat: bedrockCCCompatEnabled,
        account_stats_pricing_rules: [],
      })
    }

    return sections
  }

  // ── Load data ──
  async function loadChannels() {
    if (abortController) abortController.abort()
    const ctrl = new AbortController()
    abortController = ctrl
    loading.value = true

    try {
      const response = await adminAPI.channels.list(
        pagination.page,
        pagination.page_size,
        {
          status: filters.status || undefined,
          search: searchQuery.value || undefined,
          sort_by: sortState.sort_by,
          sort_order: sortState.sort_order,
        },
        { signal: ctrl.signal },
      )

      if (ctrl.signal.aborted || abortController !== ctrl) return
      channels.value = response.items || []
      pagination.total = response.total
    } catch (error: unknown) {
      const e = error as { name?: string; code?: string }
      if (e?.name === 'AbortError' || e?.code === 'ERR_CANCELED') return
      appStore.showError(
        extractApiErrorMessage(error, t('admin.channels.loadError', 'Failed to load channels')),
      )
    } finally {
      if (abortController === ctrl) {
        loading.value = false
        abortController = null
      }
    }
  }

  async function loadGroups() {
    groupsLoading.value = true
    try {
      allGroups.value = await adminAPI.groups.getAll()
    } catch (error) {
      console.error('Error loading groups:', error)
    } finally {
      groupsLoading.value = false
    }
  }

  async function loadAllChannelsForConflict() {
    try {
      const response = await adminAPI.channels.list(1, 1000)
      allChannelsForConflict.value = response.items || []
    } catch (error) {
      // Fallback to current page data
      allChannelsForConflict.value = channels.value
    }
  }

  let searchTimeout: ReturnType<typeof setTimeout>
  function handleSearch() {
    clearTimeout(searchTimeout)
    searchTimeout = setTimeout(() => {
      pagination.page = 1
      loadChannels()
    }, 300)
  }

  function handlePageChange(page: number) {
    pagination.page = page
    loadChannels()
  }

  function handlePageSizeChange(pageSize: number) {
    pagination.page_size = pageSize
    pagination.page = 1
    loadChannels()
  }

  function handleSort(key: string, order: 'asc' | 'desc') {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    loadChannels()
  }

  // ── Dialog ──
  function resetForm() {
    form.name = ''
    form.description = ''
    form.status = 'active'
    form.restrict_models = false
    form.billing_model_source = 'channel_mapped'
    form.platforms = []
    form.apply_pricing_to_account_stats = false
    activeTab.value = 'basic'
    ruleAccountSearchRunner.clearAll()
    clearAllRuleAccountSearchState()
    ruleAccountNameCache.value = {}
  }

  async function openCreateDialog() {
    editingChannel.value = null
    resetForm()
    await Promise.all([loadGroups(), loadAllChannelsForConflict()])
    showDialog.value = true
  }

  async function openEditDialog(channel: Channel) {
    editingChannel.value = channel
    form.name = channel.name
    form.description = channel.description || ''
    form.status = channel.status
    form.restrict_models = channel.restrict_models || false
    form.billing_model_source = channel.billing_model_source || 'channel_mapped'
    form.apply_pricing_to_account_stats = channel.apply_pricing_to_account_stats || false
    // Must load groups first so apiToForm can map groupID → platform
    await Promise.all([loadGroups(), loadAllChannelsForConflict()])
    form.platforms = apiToForm(channel)

    // Distribute channel-level rules into per-platform sections
    distributeRulesToPlatforms(channel.account_stats_pricing_rules || [])

    // Populate ruleAccountNameCache for existing rule accounts
    await populateRuleAccountNameCache()

    showDialog.value = true
  }

  /** Distribute flat channel-level rules into the matching platform section based on group_ids */
  function distributeRulesToPlatforms(apiRules: AccountStatsPricingRule[]) {
    // Build groupID → platform lookup
    const groupPlatformMap = new Map<string, GroupPlatform>()
    for (const g of allGroups.value) {
      groupPlatformMap.set(g.id, g.platform)
    }

    for (const apiRule of apiRules) {
      // Infer platform from group_ids
      const platforms = new Set<GroupPlatform>()
      for (const gid of apiRule.group_ids || []) {
        const p = groupPlatformMap.get(gid)
        if (p === 'openai') platforms.add(p)
      }
      // If pricing has a platform field, use that as fallback
      if (platforms.size === 0 && apiRule.pricing?.length > 0) {
        const p = apiRule.pricing[0].platform as GroupPlatform | undefined
        if (p) platforms.add(p)
      }
      const targetPlatform = platforms.size >= 1 ? [...platforms][0] : null
      if (!targetPlatform) continue

      const section = form.platforms.find((s) => s.platform === targetPlatform)
      if (!section) continue

      const formRule: FormPricingRule = {
        name: apiRule.name || '',
        group_ids: [...(apiRule.group_ids || [])],
        account_ids: [...(apiRule.account_ids || [])],
        pricing: (apiRule.pricing || []).map(
          (p) =>
            ({
              models: [...(p.models || [])],
              billing_mode: p.billing_mode,
              input_price: perTokenToMTok(p.input_price),
              output_price: perTokenToMTok(p.output_price),
              cache_write_price: perTokenToMTok(p.cache_write_price),
              cache_write_1h_price: perTokenToMTok(p.cache_write_1h_price),
              cache_write_12h_price: perTokenToMTok(p.cache_write_12h_price),
              cache_read_price: perTokenToMTok(p.cache_read_price),
              reasoning_effort_multipliers: p.reasoning_effort_multipliers,
              image_input_price: perTokenToMTok(p.image_input_price),
              image_cache_read_price: perTokenToMTok(p.image_cache_read_price),
              image_output_price: perTokenToMTok(p.image_output_price),
              per_request_price: p.per_request_price,
              intervals: apiIntervalsToForm(p.intervals || []),
              time_pricing: createDefaultTimePricingForm(),
            }) as PricingFormEntry,
        ),
      }
      section.account_stats_pricing_rules.push(formRule)
    }
  }

  /** Populate ruleAccountNameCache by fetching account details for all account_ids in rules */
  async function populateRuleAccountNameCache() {
    const allAccountIds = new Set<string>()
    for (const section of form.platforms) {
      for (const rule of section.account_stats_pricing_rules) {
        for (const id of rule.account_ids) {
          allAccountIds.add(id)
        }
      }
    }
    if (allAccountIds.size === 0) return

    // Fetch account details in parallel (batch of individual getById calls)
    const ids = [...allAccountIds]
    const results = await Promise.allSettled(ids.map((id) => adminAPI.accounts.getById(id)))
    for (let i = 0; i < ids.length; i++) {
      const result = results[i]
      if (result.status === 'fulfilled') {
        ruleAccountNameCache.value[ids[i]] = result.value.name
      }
      // If rejected, the cache won't have the name, so it'll show "#ID" which is acceptable
    }
  }

  function closeDialog() {
    showDialog.value = false
    editingChannel.value = null
    resetForm()
  }

  async function handleSubmit() {
    if (submitting.value) return
    if (!form.name.trim()) {
      appStore.showError(t('admin.channels.nameRequired', 'Please enter a channel name'))
      return
    }

    // Check for pricing entries with empty models (would be silently skipped)
    for (const section of form.platforms.filter((s) => s.enabled)) {
      if (section.group_ids.length === 0) {
        const platformLabel = t('admin.groups.platforms.' + section.platform, section.platform)
        appStore.showError(t('admin.channels.noGroupsSelected', { platform: platformLabel }))
        activeTab.value = section.platform
        return
      }
      for (const entry of section.model_pricing) {
        if (entry.models.length === 0) {
          const platformLabel = t('admin.groups.platforms.' + section.platform, section.platform)
          appStore.showError(t('admin.channels.emptyModelsInPricing', { platform: platformLabel }))
          activeTab.value = section.platform
          return
        }
      }
    }

    // Check model pattern conflicts per platform (duplicate / wildcard overlap)
    for (const section of form.platforms.filter((s) => s.enabled)) {
      // Collect all pricing models for this platform
      const allModels: string[] = []
      for (const entry of section.model_pricing) {
        allModels.push(...entry.models)
      }
      const pricingConflict = findModelConflict(allModels)
      if (pricingConflict) {
        appStore.showError(
          t('admin.channels.modelConflict', { model1: pricingConflict[0], model2: pricingConflict[1] }),
        )
        activeTab.value = section.platform
        return
      }
      // Check model mapping source pattern conflicts
      const mappingKeys = Object.keys(section.model_mapping)
      if (mappingKeys.length > 0) {
        const mappingConflict = findModelConflict(mappingKeys)
        if (mappingConflict) {
          appStore.showError(
            t('admin.channels.mappingConflict', { model1: mappingConflict[0], model2: mappingConflict[1] }),
          )
          activeTab.value = section.platform
          return
        }
      }
    }

    // 校验 per_request/image 模式必须有价格 (只校验启用的平台)
    for (const section of form.platforms.filter((s) => s.enabled)) {
      for (const entry of section.model_pricing) {
        if (entry.models.length === 0) continue
        if (
          (entry.billing_mode === 'per_request' || entry.billing_mode === 'image') &&
          (entry.per_request_price == null || entry.per_request_price === '') &&
          (!entry.intervals || entry.intervals.length === 0)
        ) {
          appStore.showError(t('admin.channels.form.perRequestPriceRequired'))
          return
        }
      }
    }

    // 校验区间合法性（范围、重叠等）
    for (const section of form.platforms.filter((s) => s.enabled)) {
      for (const entry of section.model_pricing) {
        if (!entry.intervals || entry.intervals.length === 0) continue
        const intervalErr = validateIntervals(entry.intervals, entry.billing_mode, t)
        if (intervalErr) {
          const platformLabel = t('admin.groups.platforms.' + section.platform, section.platform)
          const modelLabel = entry.models.join(', ') || t('admin.channels.form.unnamed')
          appStore.showError(`${platformLabel} - ${modelLabel}: ${intervalErr}`)
          activeTab.value = section.platform
          return
        }
      }
    }

    // 校验时间段定价，并切换到对应平台便于修正
    for (const section of form.platforms.filter((s) => s.enabled)) {
      for (const entry of section.model_pricing) {
        const timePricingError = validateTimePricing(entry.time_pricing, t)
        if (timePricingError) {
          const platformLabel = t('admin.groups.platforms.' + section.platform, section.platform)
          const modelLabel = entry.models.join(', ') || t('admin.channels.form.unnamed')
          appStore.showError(`${platformLabel} - ${modelLabel}: ${timePricingError}`)
          activeTab.value = section.platform
          return
        }
      }
    }

    for (const section of form.platforms.filter((s) => s.enabled)) {
      for (const entry of [
        ...section.model_pricing,
        ...section.account_stats_pricing_rules.flatMap((rule) => rule.pricing),
      ]) {
        if (validateReasoningEffortMultipliers(entry.reasoning_effort_multipliers, t)) {
          const platformLabel = t('admin.groups.platforms.' + section.platform, section.platform)
          const modelLabel = entry.models.join(', ') || t('admin.channels.form.unnamed')
          appStore.showError(
            `${platformLabel} - ${modelLabel}: ${t('admin.channels.form.multiplierPositive')}`,
          )
          activeTab.value = section.platform
          return
        }
      }
    }

    const { group_ids, model_pricing, model_mapping, features_config } = formToAPI()

    submitting.value = true
    try {
      if (editingChannel.value) {
        const req: UpdateChannelRequest = {
          name: form.name.trim(),
          description: form.description.trim() || undefined,
          status: form.status,
          group_ids,
          model_pricing,
          model_mapping: Object.keys(model_mapping).length > 0 ? model_mapping : {},
          billing_model_source: form.billing_model_source,
          restrict_models: form.restrict_models,
          features_config,
          apply_pricing_to_account_stats: form.apply_pricing_to_account_stats,
          account_stats_pricing_rules: accountStatsRulesToAPI(),
        }
        await adminAPI.channels.update(editingChannel.value.id, req)
        appStore.showSuccess(t('admin.channels.updateSuccess', 'Channel updated'))
      } else {
        const req: CreateChannelRequest = {
          name: form.name.trim(),
          description: form.description.trim() || undefined,
          group_ids,
          model_pricing,
          model_mapping: Object.keys(model_mapping).length > 0 ? model_mapping : {},
          billing_model_source: form.billing_model_source,
          restrict_models: form.restrict_models,
          features_config,
          apply_pricing_to_account_stats: form.apply_pricing_to_account_stats,
          account_stats_pricing_rules: accountStatsRulesToAPI(),
        }
        await adminAPI.channels.create(req)
        appStore.showSuccess(t('admin.channels.createSuccess', 'Channel created'))
      }
      closeDialog()
      loadChannels()
    } catch (error: unknown) {
      appStore.showError(
        extractApiErrorMessage(
          error,
          editingChannel.value
            ? t('admin.channels.updateError', 'Failed to update channel')
            : t('admin.channels.createError', 'Failed to create channel'),
        ),
      )
    } finally {
      submitting.value = false
    }
  }

  // ── Toggle status ──
  async function toggleChannelStatus(channel: Channel) {
    const newStatus = channel.status === 'active' ? 'disabled' : 'active'
    try {
      await adminAPI.channels.update(channel.id, { status: newStatus })
      if (filters.status && filters.status !== newStatus) {
        // Item no longer matches the active filter — reload list
        await loadChannels()
      } else {
        channel.status = newStatus
      }
    } catch (error) {
      appStore.showError(t('admin.channels.updateError', 'Failed to update channel'))
      console.error('Error toggling channel status:', error)
    }
  }

  // ── Delete ──
  function handleDelete(channel: Channel) {
    deletingChannel.value = channel
    showDeleteDialog.value = true
  }

  async function confirmDelete() {
    if (!deletingChannel.value) return

    try {
      await adminAPI.channels.remove(deletingChannel.value.id)
      appStore.showSuccess(t('admin.channels.deleteSuccess', 'Channel deleted'))
      showDeleteDialog.value = false
      deletingChannel.value = null
      loadChannels()
    } catch (error: unknown) {
      appStore.showError(
        extractApiErrorMessage(error, t('admin.channels.deleteError', 'Failed to delete channel')),
      )
    }
  }

  // ── Lifecycle ──
  onMounted(() => {
    loadChannels()
    loadGroups()
    loadWebSearchGlobalState()
    document.addEventListener('click', handleRuleAccountClickOutside)
  })

  onUnmounted(() => {
    clearTimeout(searchTimeout)
    abortController?.abort()
    document.removeEventListener('click', handleRuleAccountClickOutside)
    ruleAccountSearchRunner.clearAll()
    clearAllRuleAccountSearchState()
  })

  const $ = ui.bindings({
    loadChannels,
    loading,
    t,
    openCreateDialog,
    handleSearch,
    searchQuery,
    statusFilterOptions,
    filters,
    columns,
    channels,
    handleSort,
    toggleChannelStatus,
    formatDate,
    openEditDialog,
    handleDelete,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    showDialog,
    editingChannel,
    closeDialog,
    submitting,
    activeTab,
    form,
    platformTextClass,
    handleSubmit,
    statusEditOptions,
    billingModelSourceOptions,
    platformOrder,
    activePlatforms,
    togglePlatform,
    groupsLoading,
    getGroupsForPlatform,
    isGroupInOtherChannel,
    toggleGroupInSection,
    platformBadgeLightClass,
    getGroupInOtherChannelLabel,
    WEB_SEARCH_EMULATION_PLATFORMS,
    webSearchGlobalEnabled,
    addMappingEntry,
    renameMappingKey,
    removeMappingEntry,
    syncLatestModels,
    syncingPlatform,
    addPricingEntry,
    updatePricingEntry,
    removePricingEntry,
    addAccountStatsRule,
    removeAccountStatsRule,
    getGroupNameById,
    getRuleAccountLabel,
    removeRuleAccount,
    onRuleAccountSearchInput,
    onRuleAccountSearchFocus,
    ruleAccountSearchKeyword,
    ruleAccountSearchResults,
    selectRuleAccount,
    showRuleAccountDropdown,
    addRulePricingEntry,
    removeRulePricingEntry,
    showDeleteDialog,
    deleteConfirmMessage,
    confirmDelete,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-249e13dbd': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-249e13dbd': '',
                    variant: 'outline',
                    onClick: $.loadChannels,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh', 'Refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-249e13dbd': '',
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-admin-channels-view__icon-3' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-249e13dbd': '',
                    onClick: $.openCreateDialog,
                    className: 'btn btn-primary',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-249e13dbd': '',
                        name: 'plus',
                        size: 'md',
                        className: 'views-admin-channels-view__icon-2',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.channels.createChannel', 'Create Channel'))}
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
            'data-s-249e13dbd': '',
            slots: {
              filters: () => (
                <div data-s-249e13dbd="" className="toolbar-surface toolbar-row">
                  {
                    <div data-s-249e13dbd="" className="toolbar-group toolbar-group--grow">
                      {
                        <div data-s-249e13dbd="" className="views-admin-channels-view__panel-3">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-249e13dbd': '',
                                name: 'search',
                                size: 'md',
                                className: 'views-admin-channels-view__icon',
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-249e13dbd': '',
                                  type: 'text',
                                  placeholder: $.t('admin.channels.searchChannels', 'Search channels...'),
                                  className: 'views-admin-channels-view__field input',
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
                            'data-s-249e13dbd': '',
                            options: $.statusFilterOptions,
                            placeholder: $.t('admin.channels.allStatus', 'All Status'),
                            className: 'views-admin-channels-view__field-2',
                            onChange: $.loadChannels,
                            modelValue: $.filters.status,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.status = $next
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
                    'data-s-249e13dbd': '',
                    columns: $.columns,
                    data: $.channels,
                    loading: $.loading,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    onSort: $.handleSort,
                    slots: {
                      'cell-name': ({ value }: any) => (
                        <span data-s-249e13dbd="" className="views-admin-channels-view__text">
                          {ui.text(value)}
                        </span>
                      ),
                      'cell-description': ({ value }: any) => (
                        <span data-s-249e13dbd="" className="views-admin-channels-view__text-2">
                          {ui.text(value || '-')}
                        </span>
                      ),
                      'cell-status': ({ row }: any) => (
                        <Toggle
                          {...ui.props({
                            'data-s-249e13dbd': '',
                            modelValue: row.status === 'active',
                            onUpdateModelValue: () => {
                              $.toggleChannelStatus(row)
                            },
                          })}
                        />
                      ),
                      'cell-group_count': ({ row }: any) => (
                        <span data-s-249e13dbd="" className="views-admin-channels-view__text-3">
                          {ui.text((row.group_ids || []).length)}{' '}
                          {ui.text($.t('admin.channels.groupsUnit', 'groups'))}
                        </span>
                      ),
                      'cell-pricing_count': ({ row }: any) => (
                        <span data-s-249e13dbd="" className="views-admin-channels-view__text-3">
                          {ui.text((row.model_pricing || []).length)}{' '}
                          {ui.text($.t('admin.channels.pricingUnit', 'pricing rules'))}
                        </span>
                      ),
                      'cell-created_at': ({ value }: any) => (
                        <span data-s-249e13dbd="" className="views-admin-channels-view__text-2">
                          {ui.text($.formatDate(value))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div data-s-249e13dbd="" className="views-admin-channels-view__panel-5">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-249e13dbd': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.openEditDialog(row)
                                },
                                className: 'views-admin-channels-view__action',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-249e13dbd': '', name: 'edit', size: 'sm' })} />}
                              {
                                <span data-s-249e13dbd="" className="views-admin-channels-view__text-4">
                                  {ui.text($.t('common.edit', 'Edit'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-249e13dbd': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleDelete(row)
                                },
                                className: 'views-admin-channels-view__action-2',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-249e13dbd': '', name: 'trash', size: 'sm' })} />}
                              {
                                <span data-s-249e13dbd="" className="views-admin-channels-view__text-4">
                                  {ui.text($.t('common.delete', 'Delete'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                        </div>
                      ),
                      empty: () => (
                        <EmptyState
                          {...ui.props({
                            'data-s-249e13dbd': '',
                            title: $.t('admin.channels.noChannelsYet', 'No Channels Yet'),
                            description: $.t(
                              'admin.channels.createFirstChannel',
                              'Create your first channel to manage model pricing',
                            ),
                            actionText: $.t('admin.channels.createChannel', 'Create Channel'),
                            onAction: $.openCreateDialog,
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
                      'data-s-249e13dbd': '',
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
            'data-s-249e13dbd': '',
            show: $.showDialog,
            title: $.editingChannel
              ? $.t('admin.channels.editChannel', 'Edit Channel')
              : $.t('admin.channels.createChannel', 'Create Channel'),
            width: 'extra-wide',
            onClose: $.closeDialog,
            slots: {
              footer: () => (
                <div data-s-249e13dbd="" className="views-admin-channels-view__panel-28">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-249e13dbd': '',
                        variant: 'outline',
                        onClick: $.closeDialog,
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel', 'Cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-249e13dbd': '',
                        type: 'submit',
                        form: 'channel-form',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                      })}
                    >
                      {ui.text(
                        $.submitting
                          ? $.t('common.submitting', 'Submitting...')
                          : $.editingChannel
                            ? $.t('common.update', 'Update')
                            : $.t('common.create', 'Create'),
                      )}
                    </button>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <div data-s-249e13dbd="" className="channel-dialog-body">
              {
                <div data-s-249e13dbd="" className="views-admin-channels-view__panel-6">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-249e13dbd': '',
                        variant: 'ghost',
                        type: 'button',
                        onClick: () => {
                          $.activeTab = 'basic'
                        },
                        className: [
                          'channel-tab',
                          $.activeTab === 'basic' ? 'channel-tab-active' : 'channel-tab-inactive',
                        ],
                      })}
                    >
                      {ui.text($.t('admin.channels.form.basicSettings'))}
                    </LiquidButton>
                  }
                  {ui.list(
                    $.form.platforms.filter((s) => s.enabled),
                    (section) => (
                      <LiquidButton
                        key={section.platform}
                        {...ui.props({
                          'data-s-249e13dbd': '',
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.activeTab = section.platform
                          },
                          className: [
                            'views-admin-channels-view__action-3 channel-tab',
                            $.activeTab === section.platform ? 'channel-tab-active' : 'channel-tab-inactive',
                          ],
                        })}
                      >
                        {
                          <PlatformIcon
                            {...ui.props({
                              'data-s-249e13dbd': '',
                              platform: section.platform,
                              size: 'xs',
                              className: $.platformTextClass(section.platform),
                            })}
                          />
                        }
                        {
                          <span
                            {...ui.dom({
                              'data-s-249e13dbd': '',
                              className: $.platformTextClass(section.platform),
                            })}
                          >
                            {ui.text($.t('admin.groups.platforms.' + section.platform, section.platform))}
                          </span>
                        }
                      </LiquidButton>
                    ),
                  )}
                </div>
              }
              {
                <form
                  {...ui.dom({
                    'data-s-249e13dbd': '',
                    id: 'channel-form',
                    onSubmit: ui.event(['prevent'], $.handleSubmit),
                    className: 'views-admin-channels-view__form',
                  })}
                >
                  {
                    <div
                      {...ui.dom({
                        'data-s-249e13dbd': '',
                        hidden: !($.activeTab === 'basic'),
                        className: 'views-admin-channels-view__panel-7',
                      })}
                    >
                      {
                        <div data-s-249e13dbd="">
                          {
                            <label data-s-249e13dbd="" className="input-label">
                              {ui.text($.t('admin.channels.form.name', 'Name'))}{' '}
                              {
                                <span data-s-249e13dbd="" className="views-admin-channels-view__text-5">
                                  {'*'}
                                </span>
                              }
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-249e13dbd': '',
                                  type: 'text',
                                  required: true,
                                  className: 'input',
                                  placeholder: $.t(
                                    'admin.channels.form.namePlaceholder',
                                    'Enter channel name',
                                  ),
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.form.name,
                                  ($next: any) => {
                                    $.form.name = $next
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
                        <div data-s-249e13dbd="">
                          {
                            <label data-s-249e13dbd="" className="input-label">
                              {ui.text($.t('admin.channels.form.description', 'Description'))}
                            </label>
                          }
                          {
                            <textarea
                              {...ui.dom(
                                {
                                  'data-s-249e13dbd': '',
                                  rows: '2',
                                  className: 'input',
                                  placeholder: $.t(
                                    'admin.channels.form.descriptionPlaceholder',
                                    'Optional description',
                                  ),
                                },
                                ui.control(
                                  'textarea',
                                  '',
                                  $.form.description,
                                  ($next: any) => {
                                    $.form.description = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {$.editingChannel ? (
                        <div data-s-249e13dbd="">
                          {
                            <label data-s-249e13dbd="" className="input-label">
                              {ui.text($.t('admin.channels.form.status', 'Status'))}
                            </label>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-249e13dbd': '',
                                options: $.statusEditOptions,
                                modelValue: $.form.status,
                                onUpdateModelValue: ($next: any) => {
                                  $.form.status = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                      {
                        <div data-s-249e13dbd="">
                          {
                            <label data-s-249e13dbd="" className="views-admin-channels-view__label">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-s-249e13dbd': '',
                                      type: 'checkbox',
                                      className: 'views-admin-channels-view__field-3',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.form.restrict_models,
                                      ($next: any) => {
                                        $.form.restrict_models = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span
                                  data-s-249e13dbd=""
                                  className="views-admin-channels-view__text-6 input-label"
                                >
                                  {ui.text($.t('admin.channels.form.restrictModels', 'Restrict Models'))}
                                </span>
                              }
                            </label>
                          }
                          {
                            <p data-s-249e13dbd="" className="views-admin-channels-view__description">
                              {ui.text(
                                $.t(
                                  'admin.channels.form.restrictModelsHint',
                                  'When enabled, only models in the pricing list are allowed. Others will be rejected.',
                                ),
                              )}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-249e13dbd="">
                          {
                            <label data-s-249e13dbd="" className="input-label">
                              {ui.text($.t('admin.channels.form.billingModelSource', 'Billing Basis'))}
                            </label>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-249e13dbd': '',
                                options: $.billingModelSourceOptions,
                                modelValue: $.form.billing_model_source,
                                onUpdateModelValue: ($next: any) => {
                                  $.form.billing_model_source = $next
                                },
                              })}
                            />
                          }
                          {
                            <p data-s-249e13dbd="" className="views-admin-channels-view__description-2">
                              {ui.text(
                                $.t(
                                  'admin.channels.form.billingModelSourceHint',
                                  'Controls which model name is used for pricing lookup',
                                ),
                              )}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-249e13dbd="" className="views-admin-channels-view__panel-8">
                          {
                            <label
                              data-s-249e13dbd=""
                              className="views-admin-channels-view__text-6 input-label"
                            >
                              {ui.text($.t('admin.channels.form.platformConfig'))}
                            </label>
                          }
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-9">
                              {ui.list($.platformOrder, (p) => (
                                <label
                                  key={p}
                                  {...ui.dom({
                                    'data-s-249e13dbd': '',
                                    className: [
                                      'views-admin-channels-view__label-2',
                                      $.activePlatforms.includes(p)
                                        ? 'views-admin-channels-view__label-9'
                                        : 'views-admin-channels-view__label-10',
                                    ],
                                  })}
                                >
                                  {
                                    <input
                                      {...ui.dom({
                                        'data-s-249e13dbd': '',
                                        type: 'checkbox',
                                        checked: $.activePlatforms.includes(p),
                                        className: 'views-admin-channels-view__field-4',
                                        onNativeChange: () => {
                                          $.togglePlatform(p)
                                        },
                                      })}
                                    />
                                  }
                                  {
                                    <PlatformIcon
                                      {...ui.props({
                                        'data-s-249e13dbd': '',
                                        platform: p,
                                        size: 'xs',
                                        className: $.platformTextClass(p),
                                      })}
                                    />
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-249e13dbd': '',
                                        className: $.platformTextClass(p),
                                      })}
                                    >
                                      {ui.text($.t('admin.groups.platforms.' + p, p))}
                                    </span>
                                  }
                                </label>
                              ))}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-249e13dbd="" className="views-admin-channels-view__panel-10">
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-11">
                              {
                                <div data-s-249e13dbd="">
                                  {
                                    <label data-s-249e13dbd="" className="views-admin-channels-view__label-3">
                                      {ui.text($.t('admin.channels.form.applyPricingToAccountStats'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-249e13dbd=""
                                      className="views-admin-channels-view__description-3"
                                    >
                                      {ui.text($.t('admin.channels.form.applyPricingToAccountStatsDesc'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-249e13dbd': '',
                                    modelValue: $.form.apply_pricing_to_account_stats,
                                    onUpdateModelValue: ($event: any) => {
                                      $.form.apply_pricing_to_account_stats = $event
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {ui.list($.form.platforms, (section, sIdx) => (
                    <div
                      key={'tab-' + section.platform}
                      {...ui.dom({
                        'data-s-249e13dbd': '',
                        hidden: !(section.enabled && $.activeTab === section.platform),
                        className: 'views-admin-channels-view__panel-12',
                      })}
                    >
                      {
                        <div data-s-249e13dbd="">
                          {
                            <label
                              data-s-249e13dbd=""
                              className="views-admin-channels-view__text-4 input-label"
                            >
                              {ui.text($.t('admin.channels.form.groups', 'Associated Groups'))}{' '}
                              {
                                <span data-s-249e13dbd="" className="views-admin-channels-view__text-5">
                                  {'*'}
                                </span>
                              }
                              {section.group_ids.length > 0 ? (
                                <span data-s-249e13dbd="" className="views-admin-channels-view__text-7">
                                  {' ('}
                                  {ui.text(
                                    $.t('admin.channels.form.selectedCount', {
                                      count: section.group_ids.length,
                                    }),
                                  )}
                                  {') '}
                                </span>
                              ) : null}
                            </label>
                          }
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-13">
                              {$.groupsLoading ? (
                                <div data-s-249e13dbd="" className="views-admin-channels-view__panel-14">
                                  {ui.text($.t('common.loading', 'Loading...'))}
                                </div>
                              ) : $.getGroupsForPlatform(section.platform).length === 0 ? (
                                <div data-s-249e13dbd="" className="views-admin-channels-view__panel-14">
                                  {ui.text(
                                    $.t('admin.channels.form.noGroupsAvailable', 'No groups available'),
                                  )}
                                </div>
                              ) : (
                                <div data-s-249e13dbd="" className="views-admin-channels-view__panel-15">
                                  {ui.list($.getGroupsForPlatform(section.platform), (group) => (
                                    <label
                                      key={group.id}
                                      {...ui.dom({
                                        'data-s-249e13dbd': '',
                                        className: [
                                          'views-admin-channels-view__label-4',
                                          [
                                            section.group_ids.includes(group.id)
                                              ? 'views-admin-channels-view__label-9'
                                              : '',
                                            $.isGroupInOtherChannel(group.id, section.platform)
                                              ? 'views-admin-channels-view__label-11'
                                              : '',
                                          ],
                                        ],
                                      })}
                                    >
                                      {
                                        <input
                                          {...ui.dom({
                                            'data-s-249e13dbd': '',
                                            type: 'checkbox',
                                            checked: section.group_ids.includes(group.id),
                                            disabled: $.isGroupInOtherChannel(group.id, section.platform),
                                            className: 'views-admin-channels-view__field-5',
                                            onNativeChange: () => {
                                              $.toggleGroupInSection(sIdx, group.id)
                                            },
                                          })}
                                        />
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-249e13dbd': '',
                                            className: [
                                              'views-admin-channels-view__text-12',
                                              $.platformTextClass(group.platform),
                                            ],
                                          })}
                                        >
                                          {ui.text(group.name)}
                                        </span>
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-249e13dbd': '',
                                            className: [
                                              'views-admin-channels-view__text-13',
                                              $.platformBadgeLightClass(group.platform),
                                            ],
                                          })}
                                        >
                                          {ui.text(group.rate_multiplier)}
                                          {'x'}
                                        </span>
                                      }
                                      {
                                        <span
                                          data-s-249e13dbd=""
                                          className="views-admin-channels-view__text-8"
                                        >
                                          {ui.text(group.account_count || 0)}
                                        </span>
                                      }
                                      {$.isGroupInOtherChannel(group.id, section.platform) ? (
                                        <span
                                          data-s-249e13dbd=""
                                          className="views-admin-channels-view__text-8"
                                        >
                                          {ui.text($.getGroupInOtherChannelLabel(group.id))}
                                        </span>
                                      ) : null}
                                    </label>
                                  ))}
                                </div>
                              )}
                            </div>
                          }
                        </div>
                      }
                      {$.WEB_SEARCH_EMULATION_PLATFORMS.has(section.platform) && $.webSearchGlobalEnabled ? (
                        <div data-s-249e13dbd="" className="views-admin-channels-view__panel-16">
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-11">
                              {
                                <div data-s-249e13dbd="">
                                  {
                                    <label data-s-249e13dbd="" className="views-admin-channels-view__label-5">
                                      {ui.text($.t('admin.channels.form.webSearchEmulation'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-249e13dbd=""
                                      className="views-admin-channels-view__description-4"
                                    >
                                      {ui.text($.t('admin.channels.form.webSearchEmulationHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-249e13dbd': '',
                                    modelValue: section.web_search_emulation,
                                    onUpdateModelValue: ($next: any) => {
                                      section.web_search_emulation = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      ) : null}
                      {section.platform === 'anthropic' ? (
                        <div data-s-249e13dbd="" className="views-admin-channels-view__panel-16">
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-17">
                              {
                                <div data-s-249e13dbd="">
                                  {
                                    <label data-s-249e13dbd="" className="views-admin-channels-view__label-5">
                                      {ui.text($.t('admin.channels.form.bedrockCCCompat'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-249e13dbd=""
                                      className="views-admin-channels-view__description-5"
                                    >
                                      {ui.text($.t('admin.channels.form.bedrockCCCompatHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-249e13dbd': '',
                                    modelValue: section.bedrock_cc_compat,
                                    onUpdateModelValue: ($next: any) => {
                                      section.bedrock_cc_compat = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      ) : null}
                      {
                        <div data-s-249e13dbd="">
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-18">
                              {
                                <label
                                  data-s-249e13dbd=""
                                  className="views-admin-channels-view__label-6 input-label"
                                >
                                  {ui.text($.t('admin.channels.form.modelMapping', 'Model Mapping'))}
                                </label>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-249e13dbd': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    onClick: () => {
                                      $.addMappingEntry(sIdx)
                                    },
                                    className: 'views-admin-channels-view__action-4',
                                  })}
                                >
                                  {' + '}
                                  {ui.text($.t('common.add', 'Add'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {Object.keys(section.model_mapping).length === 0 ? (
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-19">
                              {ui.text(
                                $.t(
                                  'admin.channels.form.noMappingRules',
                                  'No mapping rules. Click "Add" to create one.',
                                ),
                              )}
                            </div>
                          ) : (
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-20">
                              {ui.list(section.model_mapping, (_, srcModel) => (
                                <div
                                  key={srcModel}
                                  data-s-249e13dbd=""
                                  className="views-admin-channels-view__panel-21"
                                >
                                  {
                                    <input
                                      {...ui.dom({
                                        'data-s-249e13dbd': '',
                                        value: srcModel,
                                        type: 'text',
                                        className: [
                                          'views-admin-channels-view__field-6 input',
                                          $.platformTextClass(section.platform),
                                        ],
                                        placeholder: $.t('admin.channels.form.mappingSource', 'Source model'),
                                        onNativeChange: ($event: any) => {
                                          $.renameMappingKey(
                                            sIdx,
                                            srcModel,
                                            ($event.target as HTMLInputElement).value,
                                          )
                                        },
                                      })}
                                    />
                                  }
                                  {
                                    <span data-s-249e13dbd="" className="views-admin-channels-view__text-9">
                                      {'→'}
                                    </span>
                                  }
                                  {
                                    <input
                                      {...ui.dom({
                                        'data-s-249e13dbd': '',
                                        value: section.model_mapping[srcModel],
                                        type: 'text',
                                        className: [
                                          'views-admin-channels-view__field-6 input',
                                          $.platformTextClass(section.platform),
                                        ],
                                        placeholder: $.t('admin.channels.form.mappingTarget', 'Target model'),
                                        onInput: ($event: any) => {
                                          section.model_mapping[srcModel] = (
                                            $event.target as HTMLInputElement
                                          ).value
                                        },
                                      })}
                                    />
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-249e13dbd': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: () => {
                                          $.removeMappingEntry(sIdx, srcModel)
                                        },
                                        className: 'views-admin-channels-view__action-5',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-249e13dbd': '', name: 'trash', size: 'sm' })}
                                        />
                                      }
                                    </LiquidButton>
                                  }
                                </div>
                              ))}
                            </div>
                          )}
                        </div>
                      }
                      {
                        <div data-s-249e13dbd="">
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-18">
                              {
                                <label
                                  data-s-249e13dbd=""
                                  className="views-admin-channels-view__label-6 input-label"
                                >
                                  {ui.text($.t('admin.channels.form.modelPricing', 'Model Pricing'))}
                                </label>
                              }
                              {
                                <div data-s-249e13dbd="" className="views-admin-channels-view__panel-21">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-249e13dbd': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: () => {
                                          $.syncLatestModels(sIdx)
                                        },
                                        disabled: $.syncingPlatform === section.platform,
                                        className: 'views-admin-channels-view__action-6',
                                      })}
                                    >
                                      {ui.text(
                                        $.syncingPlatform === section.platform
                                          ? $.t('admin.channels.form.syncingModels')
                                          : $.t('admin.channels.form.syncLatestModels'),
                                      )}
                                    </LiquidButton>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-249e13dbd': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: () => {
                                          $.addPricingEntry(sIdx)
                                        },
                                        className: 'views-admin-channels-view__action-4',
                                      })}
                                    >
                                      {' + '}
                                      {ui.text($.t('common.add', 'Add'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {section.model_pricing.length === 0 ? (
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-19">
                              {ui.text(
                                $.t(
                                  'admin.channels.form.noPricingRules',
                                  'No pricing rules yet. Click "Add" to create one.',
                                ),
                              )}
                            </div>
                          ) : (
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-22">
                              {ui.list(section.model_pricing, (entry, idx) => (
                                <PricingEntryCard
                                  key={idx}
                                  {...ui.props({
                                    'data-s-249e13dbd': '',
                                    entry: entry,
                                    platform: section.platform,
                                    enableTimePricing: true,
                                    onUpdate: ($event: any) => {
                                      $.updatePricingEntry(sIdx, idx, $event)
                                    },
                                    onRemove: () => {
                                      $.removePricingEntry(sIdx, idx)
                                    },
                                  })}
                                />
                              ))}
                            </div>
                          )}
                        </div>
                      }
                      {
                        <div data-s-249e13dbd="" className="views-admin-channels-view__panel-23">
                          {
                            <div data-s-249e13dbd="" className="views-admin-channels-view__panel-11">
                              {
                                <h4 data-s-249e13dbd="" className="views-admin-channels-view__label-3">
                                  {ui.text($.t('admin.channels.form.accountStatsPricingRules'))}
                                </h4>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-249e13dbd': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    onClick: () => {
                                      $.addAccountStatsRule(sIdx)
                                    },
                                    className: 'views-admin-channels-view__action-7',
                                  })}
                                >
                                  {' + '}
                                  {ui.text($.t('admin.channels.form.addRule'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {section.account_stats_pricing_rules.length === 0 ? (
                            <p data-s-249e13dbd="" className="views-admin-channels-view__description-6">
                              {ui.text($.t('admin.channels.form.noRulesConfigured'))}
                            </p>
                          ) : null}
                          {ui.list(section.account_stats_pricing_rules, (rule, ruleIndex) => (
                            <div
                              key={ruleIndex}
                              data-s-249e13dbd=""
                              className="views-admin-channels-view__panel-24"
                            >
                              {
                                <div data-s-249e13dbd="" className="views-admin-channels-view__panel-11">
                                  {
                                    <input
                                      {...ui.dom(
                                        {
                                          'data-s-249e13dbd': '',
                                          placeholder: $.t('admin.channels.form.ruleName'),
                                          className: 'views-admin-channels-view__field-7',
                                        },
                                        ui.control(
                                          'input',
                                          '',
                                          rule.name,
                                          ($next: any) => {
                                            rule.name = $next
                                          },
                                          [],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-249e13dbd': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: () => {
                                          $.removeAccountStatsRule(sIdx, ruleIndex)
                                        },
                                        className: 'views-admin-channels-view__action-8',
                                      })}
                                    >
                                      {ui.text($.t('common.delete'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                              {
                                <div data-s-249e13dbd="">
                                  {
                                    <label data-s-249e13dbd="" className="views-admin-channels-view__label-7">
                                      {ui.text($.t('admin.channels.form.ruleGroups'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-249e13dbd="" className="views-admin-channels-view__panel-25">
                                      {ui.list(section.group_ids, (gid) => (
                                        <label
                                          key={gid}
                                          {...ui.dom({
                                            'data-s-249e13dbd': '',
                                            className: [
                                              'views-admin-channels-view__label-8',
                                              rule.group_ids.includes(gid)
                                                ? 'views-admin-channels-view__label-12'
                                                : 'views-admin-channels-view__label-10',
                                            ],
                                          })}
                                        >
                                          {
                                            <input
                                              {...ui.dom({
                                                'data-s-249e13dbd': '',
                                                type: 'checkbox',
                                                checked: rule.group_ids.includes(gid),
                                                className: 'views-admin-channels-view__field-5',
                                                onNativeChange: () => {
                                                  rule.group_ids.includes(gid)
                                                    ? rule.group_ids.splice(rule.group_ids.indexOf(gid), 1)
                                                    : rule.group_ids.push(gid)
                                                },
                                              })}
                                            />
                                          }
                                          {
                                            <span
                                              {...ui.dom({
                                                'data-s-249e13dbd': '',
                                                className: [
                                                  'views-admin-channels-view__text-12',
                                                  $.platformTextClass(section.platform),
                                                ],
                                              })}
                                            >
                                              {ui.text($.getGroupNameById(gid))}
                                            </span>
                                          }
                                        </label>
                                      ))}
                                    </div>
                                  }
                                  {section.group_ids.length === 0 ? (
                                    <p
                                      data-s-249e13dbd=""
                                      className="views-admin-channels-view__description-2"
                                    >
                                      {ui.text($.t('admin.channels.form.noGroupsInChannel'))}
                                    </p>
                                  ) : null}
                                </div>
                              }
                              {
                                <div data-s-249e13dbd="">
                                  {
                                    <label data-s-249e13dbd="" className="views-admin-channels-view__label-7">
                                      {ui.text($.t('admin.channels.form.ruleAccounts'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-249e13dbd="" className="views-admin-channels-view__panel-25">
                                      {ui.list(rule.account_ids, (accountId) => (
                                        <span
                                          key={accountId}
                                          data-s-249e13dbd=""
                                          className="views-admin-channels-view__text-10"
                                        >
                                          {
                                            <span
                                              {...ui.dom({
                                                'data-s-249e13dbd': '',
                                                className: [
                                                  'views-admin-channels-view__text-12',
                                                  $.platformTextClass(section.platform),
                                                ],
                                              })}
                                            >
                                              {ui.text($.getRuleAccountLabel(accountId))}
                                            </span>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-249e13dbd': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                onClick: () => {
                                                  $.removeRuleAccount(rule, accountId)
                                                },
                                                className: 'views-admin-channels-view__action-9',
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-249e13dbd': '',
                                                    name: 'x',
                                                    size: 'xs',
                                                  })}
                                                />
                                              }
                                            </LiquidButton>
                                          }
                                        </span>
                                      ))}
                                    </div>
                                  }
                                  {
                                    <div
                                      data-s-249e13dbd=""
                                      className="views-admin-channels-view__panel-26 rule-account-search-container"
                                    >
                                      {
                                        <input
                                          {...ui.dom(
                                            {
                                              'data-s-249e13dbd': '',
                                              type: 'text',
                                              className: 'views-admin-channels-view__field-8 input',
                                              placeholder: $.t(
                                                'admin.channels.form.searchAccountPlaceholder',
                                              ),
                                              onInput: () => {
                                                $.onRuleAccountSearchInput(section.platform, ruleIndex)
                                              },
                                              onFocus: () => {
                                                $.onRuleAccountSearchFocus(section.platform, ruleIndex)
                                              },
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.ruleAccountSearchKeyword[`${section.platform}-${ruleIndex}`],
                                              ($next: any) => {
                                                $.ruleAccountSearchKeyword[
                                                  `${section.platform}-${ruleIndex}`
                                                ] = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {$.showRuleAccountDropdown[`${section.platform}-${ruleIndex}`] &&
                                      ($.ruleAccountSearchResults[`${section.platform}-${ruleIndex}`]
                                        ?.length ?? 0) > 0 ? (
                                        <div
                                          data-s-249e13dbd=""
                                          className="views-admin-channels-view__panel-27 dropdown dropdown--menu"
                                        >
                                          {ui.list(
                                            $.ruleAccountSearchResults[`${section.platform}-${ruleIndex}`],
                                            (account) => (
                                              <LiquidButton
                                                key={account.id}
                                                {...ui.props({
                                                  'data-s-249e13dbd': '',
                                                  variant: 'ghost',
                                                  type: 'button',
                                                  onClick: () => {
                                                    $.selectRuleAccount(
                                                      rule,
                                                      account,
                                                      section.platform,
                                                      ruleIndex,
                                                    )
                                                  },
                                                  className: [
                                                    'views-admin-channels-view__action-10 dropdown-item',
                                                    {
                                                      'views-admin-channels-view__action-11':
                                                        rule.account_ids.includes(account.id),
                                                    },
                                                  ],
                                                  disabled: rule.account_ids.includes(account.id),
                                                })}
                                              >
                                                {
                                                  <span
                                                    {...ui.dom({
                                                      'data-s-249e13dbd': '',
                                                      className: $.platformTextClass(account.platform),
                                                    })}
                                                  >
                                                    {ui.text(account.name)}
                                                  </span>
                                                }
                                                {
                                                  <span
                                                    data-s-249e13dbd=""
                                                    className="views-admin-channels-view__text-11"
                                                  >
                                                    {'#'}
                                                    {ui.text(account.id)}
                                                  </span>
                                                }
                                              </LiquidButton>
                                            ),
                                          )}
                                        </div>
                                      ) : null}
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-249e13dbd=""
                                      className="views-admin-channels-view__description-2"
                                    >
                                      {ui.text($.t('admin.channels.form.ruleAccountsHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-249e13dbd="">
                                  {
                                    <div data-s-249e13dbd="" className="views-admin-channels-view__panel-18">
                                      {
                                        <label
                                          data-s-249e13dbd=""
                                          className="views-admin-channels-view__label-7"
                                        >
                                          {ui.text($.t('admin.channels.form.ruleModelPricing'))}
                                        </label>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-249e13dbd': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            onClick: () => {
                                              $.addRulePricingEntry(sIdx, ruleIndex)
                                            },
                                            className: 'views-admin-channels-view__action-4',
                                          })}
                                        >
                                          {' + '}
                                          {ui.text($.t('common.add'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                  {rule.pricing.length === 0 ? (
                                    <div data-s-249e13dbd="" className="views-admin-channels-view__panel-19">
                                      {ui.text($.t('admin.channels.form.noPricingRules'))}
                                    </div>
                                  ) : (
                                    <div data-s-249e13dbd="" className="views-admin-channels-view__panel-22">
                                      {ui.list(rule.pricing, (entry, pIdx) => (
                                        <PricingEntryCard
                                          key={pIdx}
                                          {...ui.props({
                                            'data-s-249e13dbd': '',
                                            entry: entry,
                                            platform: section.platform,
                                            onUpdate: ($event: any) => {
                                              rule.pricing.splice(pIdx, 1, $event)
                                            },
                                            onRemove: () => {
                                              $.removeRulePricingEntry(sIdx, ruleIndex, pIdx)
                                            },
                                          })}
                                        />
                                      ))}
                                    </div>
                                  )}
                                </div>
                              }
                            </div>
                          ))}
                        </div>
                      }
                    </div>
                  ))}
                </form>
              }
            </div>
          }
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-249e13dbd': '',
            show: $.showDeleteDialog,
            title: $.t('admin.channels.deleteChannel', 'Delete Channel'),
            message: $.deleteConfirmMessage,
            confirmText: $.t('common.delete', 'Delete'),
            cancelText: $.t('common.cancel', 'Cancel'),
            danger: true,
            onConfirm: $.confirmDelete,
            onCancel: () => {
              $.showDeleteDialog = false
            },
          })}
        />
      }
    </AppLayout>
  )
})
