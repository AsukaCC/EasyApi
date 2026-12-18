import { LiquidButton } from '@/components/liquid'
import ModerationEngineSettings from '@/components/admin/ModerationEngineSettings'
import DateTimePicker from '@/components/common/DateTimePicker'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, onUnmounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import Toggle from '@/components/common/Toggle'
import RiskControlSystemSettings from '@/components/admin/RiskControlSystemSettings'
import Pagination from '@/components/common/Pagination'
import ModelWhitelistSelector from '@/components/account/ModelWhitelistSelector'
import ProxySelector from '@/components/common/ProxySelector'
import { adminAPI } from '@/api/admin'
import type {
  ContentModerationAPIKeyLoad,
  ContentModerationAPIKeyStatus,
  ContentModerationConfig,
  ContentModerationLog,
  ContentModerationModelFilter,
  ContentModerationModelFilterType,
  ContentModerationRuntimeStatus,
  ContentModerationTestAuditResult,
  KeywordBlockingMode,
  ModerationMode,
  UpdateContentModerationConfig,
} from '@/api/admin/riskControl'
import type { AdminGroup, Proxy, SelectOption } from '@/types'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { formatDateTime as formatDateTimeValue } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('RiskControlView', [], [], [], (_ctx) => {
  type SettingsTab = 'basic' | 'scope' | 'runtime' | 'response' | 'riskThresholds' | 'retention' | 'keywords'
  type WorkerSlotState = 'active' | 'idle' | 'disabled'
  type APIKeysWriteMode = 'append' | 'replace'
  type OverviewIcon = 'shield' | 'key' | 'users' | 'document'
  type OverviewItem = {
    key: string
    label: string
    value: string
    meta: string
    icon: OverviewIcon
    iconClass: string
    badge?: string
    badgeClass?: string
  }
  type ModerationScoreRow = {
    category: string
    score: number
    threshold: number
    hit: boolean
  }
  type RiskThresholdRow = {
    category: string
    value: number
    defaultValue: number
  }

  const maxModerationTestImages = 1
  const maxModerationTestImageSize = 8 * 1024 * 1024
  const maxVisibleApiKeyRows: number = 3
  const blockedKeywordMax = 10000
  const riskThresholdDefaults: Record<string, number> = {
    harassment: 98,
    'harassment/threatening': 90,
    hate: 65,
    'hate/threatening': 65,
    illicit: 95,
    'illicit/violent': 95,
    'self-harm': 65,
    'self-harm/intent': 85,
    'self-harm/instructions': 65,
    sexual: 65,
    'sexual/minors': 65,
    violence: 95,
    'violence/graphic': 95,
  }
  const riskThresholdCategories = Object.keys(riskThresholdDefaults)

  const { t } = useI18n()
  const appStore = useAppStore()
  const defaultBlockMessage = () => t('admin.riskControl.defaultBlockMessage')

  const loading = ref(true)
  const saving = ref(false)
  const logsLoading = ref(false)
  const statusLoading = ref(false)
  const apiKeyTesting = ref(false)
  const hashActionLoading = ref(false)
  const unbanningUserID = ref<string | null>(null)
  const settingsOpen = ref(false)
  const activeSettingsTab = ref<SettingsTab>('basic')
  const groupSearch = ref('')
  const flaggedHashInput = ref('')
  const groups = ref<AdminGroup[]>([])
  const proxies = ref<Proxy[]>([])
  const logs = ref<ContentModerationLog[]>([])
  const status = ref<ContentModerationRuntimeStatus | null>(null)
  const testedApiKeyStatuses = ref<ContentModerationAPIKeyStatus[]>([])
  const pendingDeleteApiKeyHashes = ref<string[]>([])
  const apiKeyRowsExpanded = ref<boolean>(false)
  const moderationTestPrompt = ref('')
  const moderationTestImages = ref<string[]>([])
  const moderationTestResult = ref<ContentModerationTestAuditResult | null>(null)
  const inputDetailRow = ref<ContentModerationLog | null>(null)
  let statusTimer: number | null = null

  const configForm = reactive({
    enabled: false,
    mode: 'pre_block' as ModerationMode,
    base_url: 'https://api.openai.com',
    model: 'omni-moderation-latest',
    proxy_id: null as string | null,
    api_keys_text: '',
    api_key_configured: false,
    api_key_masked: '',
    api_key_count: 0,
    api_key_masks: [] as string[],
    api_key_statuses: [] as ContentModerationAPIKeyStatus[],
    api_keys_mode: 'append' as APIKeysWriteMode,
    clear_api_key: false,
    timeout_ms: 3000,
    retry_count: 2,
    sample_rate: 100,
    all_groups: true,
    group_ids: [] as string[],
    record_non_hits: false,
    worker_count: 4,
    queue_size: 32768,
    block_status: 403,
    block_message: defaultBlockMessage(),
    email_on_hit: true,
    auto_ban_enabled: true,
    cyber_policy_exclude_from_ban_count: false,
    ban_threshold: 10,
    violation_window_hours: 720,
    hit_retention_days: 180,
    non_hit_retention_days: 3,
    pre_hash_check_enabled: false,
    thresholds: { ...riskThresholdDefaults } as Record<string, number>,
    blocked_keywords_text: '',
    keyword_blocking_mode: 'keyword_and_api' as KeywordBlockingMode,
    model_filter_type: 'all' as ContentModerationModelFilterType,
    model_filter_models: [] as string[],
  })

  const pagination = reactive({
    page: 1,
    page_size: 20,
    total: 0,
    pages: 1,
  })

  const filters = reactive({
    result: '',
    group_id: '',
    endpoint: '',
    search: '',
    from: '',
    to: '',
  })

  const settingsTabs = computed<Array<{ id: SettingsTab; label: string }>>(() => [
    { id: 'basic', label: t('admin.riskControl.tabs.basic') },
    { id: 'scope', label: t('admin.riskControl.tabs.scope') },
    { id: 'runtime', label: t('admin.riskControl.tabs.runtime') },
    { id: 'response', label: t('admin.riskControl.tabs.response') },
    { id: 'riskThresholds', label: t('admin.riskControl.tabs.riskThresholds') },
    { id: 'keywords', label: t('admin.riskControl.tabs.keywords') },
    { id: 'retention', label: t('admin.riskControl.tabs.retention') },
  ])

  const modeOptions = computed<SelectOption[]>(() => [
    { value: 'pre_block', label: t('admin.riskControl.modePreBlock') },
    { value: 'observe', label: t('admin.riskControl.modeObserve') },
    { value: 'off', label: t('admin.riskControl.modeOff') },
  ])

  const keywordBlockingModeOptions = computed<
    Array<{ value: KeywordBlockingMode; label: string; description: string }>
  >(() => [
    {
      value: 'keyword_and_api',
      label: t('admin.riskControl.keywordModeKeywordAndApi'),
      description: t('admin.riskControl.keywordModeKeywordAndApiDesc'),
    },
    {
      value: 'keyword_only',
      label: t('admin.riskControl.keywordModeKeywordOnly'),
      description: t('admin.riskControl.keywordModeKeywordOnlyDesc'),
    },
    {
      value: 'api_only',
      label: t('admin.riskControl.keywordModeApiOnly'),
      description: t('admin.riskControl.keywordModeApiOnlyDesc'),
    },
  ])

  const modelFilterOptions = computed<
    Array<{ value: ContentModerationModelFilterType; label: string; description: string }>
  >(() => [
    {
      value: 'all',
      label: t('admin.riskControl.modelFilterAll'),
      description: t('admin.riskControl.modelFilterAllDesc'),
    },
    {
      value: 'include',
      label: t('admin.riskControl.modelFilterInclude'),
      description: t('admin.riskControl.modelFilterIncludeDesc'),
    },
    {
      value: 'exclude',
      label: t('admin.riskControl.modelFilterExclude'),
      description: t('admin.riskControl.modelFilterExcludeDesc'),
    },
  ])

  type KeywordNoticeView = {
    title: string
    description: string
    icon: 'infoCircle' | 'exclamationTriangle'
    toneClass: string
    iconClass: string
    titleClass: string
  }

  const keywordNoticeTones = {
    info: {
      icon: 'infoCircle' as const,
      toneClass: 'views-admin-risk-control-view__state',
      iconClass: 'views-admin-risk-control-view__state-2',
      titleClass: 'views-admin-risk-control-view__state-3',
    },
    warning: {
      icon: 'exclamationTriangle' as const,
      toneClass: 'views-admin-risk-control-view__state-4',
      iconClass: 'views-admin-risk-control-view__state-5',
      titleClass: 'views-admin-risk-control-view__state-6',
    },
  }

  const keywordNotice = computed<KeywordNoticeView>(() => {
    const strategy = configForm.keyword_blocking_mode
    if (strategy === 'api_only') {
      return {
        ...keywordNoticeTones.info,
        title: t('admin.riskControl.keywordModeApiOnlyNotice'),
        description: t('admin.riskControl.keywordModeApiOnlyDesc'),
      }
    }
    if (configForm.mode !== 'pre_block') {
      return {
        ...keywordNoticeTones.warning,
        title: t('admin.riskControl.blockedKeywordsModeWarning', { mode: modeLabel(configForm.mode) }),
        description: t('admin.riskControl.blockedKeywordsDescription'),
      }
    }
    if (strategy === 'keyword_only') {
      return {
        ...keywordNoticeTones.info,
        title: t('admin.riskControl.keywordModeKeywordOnlyNotice'),
        description: t('admin.riskControl.keywordModeKeywordOnlyDesc'),
      }
    }
    return {
      ...keywordNoticeTones.info,
      title: t('admin.riskControl.blockedKeywordsPreBlockHint'),
      description: t('admin.riskControl.blockedKeywordsDescription'),
    }
  })

  const resultOptions = computed<SelectOption[]>(() => [
    { value: '', label: t('admin.riskControl.result.all') },
    { value: 'hit', label: t('admin.riskControl.result.hit') },
    { value: 'blocked', label: t('admin.riskControl.result.blocked') },
    { value: 'pass', label: t('admin.riskControl.result.pass') },
    { value: 'error', label: t('admin.riskControl.result.error') },
  ])

  const endpointOptions = computed<SelectOption[]>(() => [
    { value: '', label: t('admin.riskControl.filters.allEndpoints') },
    { value: '/v1/messages', label: '/v1/messages' },
    { value: '/v1/responses', label: '/v1/responses' },
    { value: '/v1/chat/completions', label: '/v1/chat/completions' },
    { value: '/v1beta/models', label: '/v1beta/models' },
    { value: '/v1/images/generations', label: '/v1/images/generations' },
    { value: '/v1/images/edits', label: '/v1/images/edits' },
  ])

  const groupFilterOptions = computed<SelectOption[]>(() => [
    { value: 0, label: t('admin.riskControl.filters.allGroups') },
    ...groups.value.map((group) => ({
      value: group.id,
      label: `${group.name} (${group.platform})`,
    })),
  ])

  const selectedGroupCount = computed(() => String(configForm.group_ids.length))

  const modelFilterModelCount = computed(() => configForm.model_filter_models.length)

  const modelFilterSummary = computed(() => {
    if (configForm.model_filter_type === 'include') {
      return t('admin.riskControl.modelFilterIncludeSummary', { count: modelFilterModelCount.value })
    }
    if (configForm.model_filter_type === 'exclude') {
      return t('admin.riskControl.modelFilterExcludeSummary', { count: modelFilterModelCount.value })
    }
    return t('admin.riskControl.modelFilterAllSummary')
  })

  const modelFilterPreviewModels = computed(() => configForm.model_filter_models.slice(0, 6))

  const hiddenModelFilterModelCount = computed(() =>
    Math.max(0, configForm.model_filter_models.length - modelFilterPreviewModels.value.length),
  )

  const filteredGroups = computed(() => {
    const keyword = groupSearch.value.trim().toLowerCase()
    if (!keyword) return groups.value
    return groups.value.filter((group) => {
      return (
        group.name.toLowerCase().includes(keyword) || String(group.platform).toLowerCase().includes(keyword)
      )
    })
  })

  const inputApiKeyCount = computed(() => parseApiKeys(configForm.api_keys_text).length)

  const blockedKeywordList = computed(() => parseBlockedKeywords(configForm.blocked_keywords_text))

  const blockedKeywordCount = computed(() => blockedKeywordList.value.length)

  const pendingDeletedApiKeyCount = computed(() => pendingDeleteApiKeyHashes.value.length)

  const effectiveStoredApiKeyCount = computed(() =>
    Math.max(0, configForm.api_key_count - pendingDeletedApiKeyCount.value),
  )

  const apiKeysPlaceholder = computed(() =>
    configForm.api_keys_mode === 'replace'
      ? t('admin.riskControl.apiKeysPlaceholderReplace')
      : t('admin.riskControl.apiKeysPlaceholder'),
  )

  const apiKeysModeHint = computed(() =>
    configForm.api_keys_mode === 'replace'
      ? t('admin.riskControl.apiKeysModeReplaceHint')
      : t('admin.riskControl.apiKeysModeAppendHint'),
  )

  const hasModerationAuditInput = computed(() => {
    return moderationTestPrompt.value.trim() !== '' || moderationTestImages.value.length > 0
  })

  const isFlaggedHashInputValid = computed(() => /^[a-fA-F0-9]{64}$/.test(flaggedHashInput.value.trim()))

  const storedApiKeyTestButtonText = computed(() => {
    if (apiKeyTesting.value) return t('admin.riskControl.testingApiKeys')
    if (hasModerationAuditInput.value) return t('admin.riskControl.testContentWithStoredApiKey')
    return t('admin.riskControl.testStoredApiKeys')
  })

  const savedApiKeyRows = computed<ContentModerationAPIKeyStatus[]>(() => {
    const rows = status.value?.api_key_statuses?.length
      ? status.value.api_key_statuses
      : configForm.api_key_statuses
    return Array.isArray(rows) ? rows : []
  })

  const apiKeyRows = computed<ContentModerationAPIKeyStatus[]>(() => [
    ...savedApiKeyRows.value,
    ...testedApiKeyStatuses.value,
  ])

  const visibleApiKeyRows = computed<ContentModerationAPIKeyStatus[]>(() => {
    if (apiKeyRowsExpanded.value) return apiKeyRows.value
    return apiKeyRows.value.slice(0, maxVisibleApiKeyRows)
  })

  const hiddenApiKeyRowCount = computed<number>(() =>
    Math.max(0, apiKeyRows.value.length - visibleApiKeyRows.value.length),
  )

  const canToggleApiKeyRows = computed<boolean>(() => apiKeyRows.value.length > maxVisibleApiKeyRows)

  const activeSavedApiKeyRows = computed<ContentModerationAPIKeyStatus[]>(() =>
    savedApiKeyRows.value.filter((row) => !isStoredApiKeyPendingDelete(row)),
  )

  const apiKeyHealthBadges = computed<
    Array<{ status: ContentModerationAPIKeyStatus['status']; count: number }>
  >(() => {
    const counts: Record<ContentModerationAPIKeyStatus['status'], number> = {
      ok: 0,
      error: 0,
      frozen: 0,
      unknown: 0,
    }
    for (const row of activeSavedApiKeyRows.value) {
      counts[row.status] = (counts[row.status] ?? 0) + 1
    }
    if (activeSavedApiKeyRows.value.length === 0 && effectiveStoredApiKeyCount.value > 0) {
      counts.unknown = effectiveStoredApiKeyCount.value
    }
    return (['ok', 'frozen', 'error', 'unknown'] as Array<ContentModerationAPIKeyStatus['status']>)
      .map((item) => ({ status: item, count: counts[item] }))
      .filter((item) => item.count > 0)
  })

  const apiKeyHealthSummary = computed(() => {
    if (!configForm.api_key_configured) return ''
    if (apiKeyHealthBadges.value.length === 0) return t('admin.riskControl.apiKeyStatusUnknown')
    return apiKeyHealthBadges.value
      .map((badge) => `${apiKeyStatusLabel(badge.status)} ${badge.count}`)
      .join(' · ')
  })

  const overviewItems = computed<OverviewItem[]>(() => [
    {
      key: 'status',
      label: t('admin.riskControl.overview.status'),
      value: configForm.enabled
        ? t('admin.riskControl.overview.enabled')
        : t('admin.riskControl.overview.disabled'),
      meta: modeLabel(configForm.mode),
      icon: 'shield',
      iconClass: configForm.enabled
        ? 'views-admin-risk-control-view__state-7'
        : 'views-admin-risk-control-view__state-8',
      badge: runtimeBadgeText.value,
      badgeClass: runtimeBadgeClass.value,
    },
    {
      key: 'api-key',
      label: t('admin.riskControl.overview.apiKey'),
      value: configForm.api_key_configured
        ? t('admin.riskControl.apiKeyCount', { count: configForm.api_key_count })
        : t('admin.riskControl.notConfigured'),
      meta: configForm.api_key_configured
        ? apiKeyHealthSummary.value || configForm.model || '-'
        : configForm.model || '-',
      icon: 'key',
      iconClass: 'views-admin-risk-control-view__state-9',
    },
    {
      key: 'scope',
      label: t('admin.riskControl.overview.groupScope'),
      value: configForm.all_groups ? t('admin.riskControl.allGroups') : selectedGroupCount.value,
      meta: modelFilterSummary.value,
      icon: 'users',
      iconClass: 'views-admin-risk-control-view__state-10',
    },
    {
      key: 'logs',
      label: t('admin.riskControl.overview.logs'),
      value: formatNumber(pagination.total),
      meta: t('admin.riskControl.overview.currentFilter'),
      icon: 'document',
      iconClass: 'views-admin-risk-control-view__state-11',
    },
  ])

  const moderationScoreRows = computed<ModerationScoreRow[]>(() => {
    const result = moderationTestResult.value
    if (!result) return []
    return Object.entries(result.category_scores || {})
      .map(([category, score]) => {
        const threshold = result.thresholds?.[category] ?? 1
        return {
          category,
          score,
          threshold,
          hit: score >= threshold,
        }
      })
      .sort((a, b) => b.score - a.score)
  })

  const riskThresholdRows = computed<RiskThresholdRow[]>(() =>
    riskThresholdCategories.map((category) => ({
      category,
      value: configForm.thresholds[category] ?? riskThresholdDefaults[category],
      defaultValue: riskThresholdDefaults[category],
    })),
  )

  const inputDetailText = computed(() => {
    if (!inputDetailRow.value) return '-'
    return inputDetailRow.value.input_excerpt || inputDetailRow.value.error || '-'
  })

  const queueUsagePercent = computed(
    () => `${Math.min(100, Math.max(0, status.value?.queue_usage_percent ?? 0)).toFixed(1)}%`,
  )

  const queueUsageStyle = computed(() => ({
    width: queueUsagePercent.value,
  }))

  const runtimeMode = computed<ModerationMode>(() => status.value?.mode ?? configForm.mode)

  const showPreBlockRuntimeCard = computed(() => runtimeMode.value === 'pre_block')

  const showWorkerRuntimeCard = computed(() => runtimeMode.value === 'observe')

  const preBlockMetricItems = computed(() => [
    {
      key: 'active',
      label: t('admin.riskControl.preBlockActive'),
      value: formatNumber(status.value?.pre_block_active ?? 0),
      meta: t('admin.riskControl.preBlockActiveHint'),
      class: 'views-admin-risk-control-view__render',
      valueClass: 'views-admin-risk-control-view__state-12',
    },
    {
      key: 'checked',
      label: t('admin.riskControl.preBlockChecked'),
      value: formatNumber(status.value?.pre_block_checked ?? 0),
      meta: t('admin.riskControl.preBlockCheckedHint'),
      class: 'views-admin-risk-control-view__render-2',
      valueClass: 'views-admin-risk-control-view__state-13',
    },
    {
      key: 'allowed',
      label: t('admin.riskControl.preBlockAllowed'),
      value: formatNumber(status.value?.pre_block_allowed ?? 0),
      meta: t('admin.riskControl.preBlockAllowedHint'),
      class: 'views-admin-risk-control-view__render-3',
      valueClass: 'views-admin-risk-control-view__state-14',
    },
    {
      key: 'blocked',
      label: t('admin.riskControl.preBlockBlocked'),
      value: formatNumber(status.value?.pre_block_blocked ?? 0),
      meta: t('admin.riskControl.preBlockBlockedHint'),
      class: 'views-admin-risk-control-view__render-4',
      valueClass: 'views-admin-risk-control-view__state-15',
    },
    {
      key: 'errors',
      label: t('admin.riskControl.preBlockErrors'),
      value: formatNumber(status.value?.pre_block_errors ?? 0),
      meta: t('admin.riskControl.preBlockErrorsHint'),
      class: 'views-admin-risk-control-view__render-5',
      valueClass: 'views-admin-risk-control-view__state-16',
    },
    {
      key: 'latency',
      label: t('admin.riskControl.preBlockAvgLatency'),
      value: `${formatNumber(status.value?.pre_block_avg_latency_ms ?? 0)} ms`,
      meta: t('admin.riskControl.preBlockAvgLatencyHint'),
      class: 'views-admin-risk-control-view__render-6',
      valueClass: 'views-admin-risk-control-view__state-17',
    },
  ])

  const preBlockAPIKeyLoads = computed<ContentModerationAPIKeyLoad[]>(() =>
    [...(status.value?.pre_block_api_key_loads ?? [])].sort((a, b) => a.index - b.index),
  )

  const preBlockAPIKeyMaxTotal = computed(() =>
    Math.max(1, ...preBlockAPIKeyLoads.value.map((item) => item.total || 0)),
  )

  const preBlockAPIKeyLoadSummaryText = computed(() =>
    t('admin.riskControl.preBlockAPIKeyLoadSummary', {
      active: formatNumber(status.value?.pre_block_api_key_active ?? 0),
      available: formatNumber(status.value?.pre_block_api_key_available_count ?? 0),
      total: formatNumber(status.value?.pre_block_api_key_total_calls ?? 0),
      workerActive: formatNumber(status.value?.active_workers ?? 0),
      workerTotal: formatNumber(status.value?.worker_count ?? configForm.worker_count),
    }),
  )

  function preBlockAPIKeyLoadWidth(total: number): string {
    return `${Math.min(100, Math.max(0, (total / preBlockAPIKeyMaxTotal.value) * 100)).toFixed(1)}%`
  }

  const workerSlots = computed(() => {
    const total = Math.max(0, status.value?.worker_count ?? configForm.worker_count)
    const active = Math.max(0, status.value?.active_workers ?? 0)
    const enabled = Boolean(
      status.value?.risk_control_enabled && status.value?.enabled && status.value?.mode !== 'off',
    )
    return Array.from({ length: total }, (_, index) => ({
      id: index + 1,
      state: (!enabled ? 'disabled' : index < active ? 'active' : 'idle') as WorkerSlotState,
      label: !enabled
        ? t('admin.riskControl.workerDisabled')
        : index < active
          ? t('admin.riskControl.workerActive')
          : t('admin.riskControl.workerIdle'),
    }))
  })

  const runtimeBadgeText = computed(() => {
    if (!status.value?.risk_control_enabled) return t('admin.riskControl.riskSwitchOff')
    if (!configForm.enabled || configForm.mode === 'off') return t('admin.riskControl.overview.disabled')
    return t('admin.riskControl.overview.enabled')
  })

  const runtimeBadgeClass = computed(() => {
    if (!status.value?.risk_control_enabled || !configForm.enabled || configForm.mode === 'off') {
      return 'views-admin-risk-control-view__state-18'
    }
    return 'views-admin-risk-control-view__text-44'
  })

  function applyConfig(config: ContentModerationConfig) {
    configForm.enabled = config.enabled
    configForm.mode = config.mode
    configForm.base_url = config.base_url || 'https://api.openai.com'
    configForm.model = config.model || 'omni-moderation-latest'
    configForm.proxy_id = config.proxy_id || null
    configForm.api_keys_text = ''
    configForm.api_key_configured = config.api_key_configured
    configForm.api_key_masked = config.api_key_masked || ''
    configForm.api_key_count = config.api_key_count || 0
    configForm.api_key_masks = Array.isArray(config.api_key_masks) ? [...config.api_key_masks] : []
    configForm.api_key_statuses = Array.isArray(config.api_key_statuses) ? [...config.api_key_statuses] : []
    configForm.api_keys_mode = 'append'
    configForm.clear_api_key = false
    pendingDeleteApiKeyHashes.value = []
    testedApiKeyStatuses.value = []
    apiKeyRowsExpanded.value = false
    configForm.timeout_ms = config.timeout_ms || 3000
    configForm.retry_count = config.retry_count ?? 2
    configForm.sample_rate = config.sample_rate ?? 100
    configForm.all_groups = config.all_groups
    configForm.group_ids = Array.isArray(config.group_ids) ? [...config.group_ids] : []
    configForm.record_non_hits = config.record_non_hits
    configForm.worker_count = config.worker_count || 4
    configForm.queue_size = config.queue_size || 32768
    configForm.block_status = config.block_status || 403
    configForm.block_message = config.block_message || defaultBlockMessage()
    configForm.email_on_hit = config.email_on_hit ?? true
    configForm.auto_ban_enabled = config.auto_ban_enabled ?? true
    configForm.cyber_policy_exclude_from_ban_count = config.cyber_policy_exclude_from_ban_count ?? false
    configForm.ban_threshold = config.ban_threshold || 10
    configForm.violation_window_hours = config.violation_window_hours || 720
    configForm.hit_retention_days = config.hit_retention_days || 180
    configForm.non_hit_retention_days = Math.min(Math.max(config.non_hit_retention_days || 3, 1), 3)
    configForm.pre_hash_check_enabled = config.pre_hash_check_enabled ?? false
    configForm.thresholds = riskThresholdsFromConfig(config.thresholds)
    configForm.blocked_keywords_text = Array.isArray(config.blocked_keywords)
      ? config.blocked_keywords.join('\n')
      : ''
    configForm.keyword_blocking_mode = normalizeKeywordBlockingMode(config.keyword_blocking_mode)
    const modelFilter = normalizeModelFilter(config.model_filter)
    configForm.model_filter_type = modelFilter.type
    configForm.model_filter_models = modelFilter.models
  }

  async function loadAll() {
    loading.value = true
    try {
      const [config, groupItems, runtimeStatus, proxyItems] = await Promise.all([
        adminAPI.riskControl.getConfig(),
        adminAPI.groups.getAll(),
        adminAPI.riskControl.getStatus(),
        // 代理列表加载失败不阻塞风控页面（仅影响下拉可选项）
        adminAPI.proxies.getAll().catch(() => [] as Proxy[]),
      ])
      applyConfig(config)
      groups.value = groupItems
      status.value = runtimeStatus
      proxies.value = proxyItems
      if (Array.isArray(runtimeStatus.api_key_statuses)) {
        configForm.api_key_statuses = [...runtimeStatus.api_key_statuses]
        prunePendingDeleteAPIKeyHashes()
      }
      await loadLogs()
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.loadFailed')))
    } finally {
      loading.value = false
    }
  }

  async function loadStatus(silent = true) {
    statusLoading.value = true
    try {
      const runtimeStatus = await adminAPI.riskControl.getStatus()
      status.value = runtimeStatus
      if (Array.isArray(runtimeStatus.api_key_statuses)) {
        configForm.api_key_statuses = [...runtimeStatus.api_key_statuses]
        prunePendingDeleteAPIKeyHashes()
      }
    } catch (err: unknown) {
      if (!silent) {
        appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.statusFailed')))
      }
    } finally {
      statusLoading.value = false
    }
  }

  async function saveConfig() {
    saving.value = true
    try {
      const modelFilterPayload = buildModelFilterPayload()
      if (modelFilterPayload.type !== 'all' && modelFilterPayload.models.length === 0) {
        appStore.showError(t('admin.riskControl.modelFilterModelsRequired'))
        return
      }
      const payload: UpdateContentModerationConfig = {
        enabled: configForm.enabled,
        mode: configForm.mode,
        base_url: configForm.base_url,
        model: configForm.model,
        proxy_id: configForm.proxy_id,
        timeout_ms: Number(configForm.timeout_ms) || 3000,
        retry_count: Number(configForm.retry_count) || 0,
        sample_rate: Number(configForm.sample_rate) || 0,
        all_groups: configForm.all_groups,
        group_ids: configForm.all_groups ? [] : [...configForm.group_ids],
        record_non_hits: configForm.record_non_hits,
        clear_api_key: configForm.clear_api_key,
        worker_count: Number(configForm.worker_count) || 4,
        queue_size: Number(configForm.queue_size) || 32768,
        block_status: Number(configForm.block_status) || 403,
        block_message: configForm.block_message || defaultBlockMessage(),
        email_on_hit: configForm.email_on_hit,
        auto_ban_enabled: configForm.auto_ban_enabled,
        cyber_policy_exclude_from_ban_count: configForm.cyber_policy_exclude_from_ban_count,
        ban_threshold: Number(configForm.ban_threshold) || 10,
        violation_window_hours: Number(configForm.violation_window_hours) || 720,
        hit_retention_days: Number(configForm.hit_retention_days) || 180,
        non_hit_retention_days: Math.min(Math.max(Number(configForm.non_hit_retention_days) || 3, 1), 3),
        pre_hash_check_enabled: configForm.pre_hash_check_enabled,
        thresholds: buildRiskThresholdPayload(),
        blocked_keywords: blockedKeywordList.value,
        keyword_blocking_mode: configForm.keyword_blocking_mode,
        model_filter: modelFilterPayload,
      }
      const keys = parseApiKeys(configForm.api_keys_text)
      if (!payload.clear_api_key && configForm.api_keys_mode === 'replace' && keys.length === 0) {
        appStore.showError(t('admin.riskControl.apiKeysReplaceNoInput'))
        return
      }
      if (keys.length > 0) {
        payload.api_keys = keys
        payload.api_keys_mode = configForm.api_keys_mode
        payload.clear_api_key = false
      }
      if (
        !payload.clear_api_key &&
        configForm.api_keys_mode !== 'replace' &&
        pendingDeleteApiKeyHashes.value.length > 0
      ) {
        payload.delete_api_key_hashes = [...pendingDeleteApiKeyHashes.value]
      }

      const updated = await adminAPI.riskControl.updateConfig(payload)
      applyConfig(updated)
      settingsOpen.value = false
      appStore.showSuccess(t('admin.riskControl.saved'))
      await Promise.all([loadStatus(true), loadLogs()])
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.saveFailed')))
    } finally {
      saving.value = false
    }
  }

  async function loadLogs() {
    logsLoading.value = true
    try {
      const params = {
        page: pagination.page,
        page_size: pagination.page_size,
        result: filters.result || undefined,
        group_id: filters.group_id || undefined,
        endpoint: filters.endpoint || undefined,
        search: filters.search || undefined,
        from: normalizeDateTimeLocal(filters.from),
        to: normalizeDateTimeLocal(filters.to),
      }
      const result = await adminAPI.riskControl.listLogs(params)
      logs.value = result.items
      pagination.total = result.total
      pagination.page = result.page
      pagination.page_size = result.page_size
      pagination.pages = result.pages
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.logsFailed')))
    } finally {
      logsLoading.value = false
    }
  }

  function canUnbanRow(row: ContentModerationLog): boolean {
    return Boolean(row.auto_banned && row.user_id && row.user_status === 'disabled')
  }

  function inputSummaryText(row: ContentModerationLog): string {
    return row.input_excerpt || row.error || '-'
  }

  function openInputDetail(row: ContentModerationLog) {
    inputDetailRow.value = row
  }

  function closeInputDetail() {
    inputDetailRow.value = null
  }

  async function unbanUser(row: ContentModerationLog) {
    if (!row.user_id || unbanningUserID.value !== null) return
    unbanningUserID.value = row.user_id
    try {
      const result = await adminAPI.riskControl.unbanUser(row.user_id)
      logs.value = logs.value.map((item) => {
        if (item.user_id !== row.user_id) return item
        return { ...item, user_status: result.status }
      })
      appStore.showSuccess(t('admin.riskControl.unbanSuccess'))
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.unbanFailed')))
    } finally {
      unbanningUserID.value = null
    }
  }

  async function deleteFlaggedHash() {
    if (!isFlaggedHashInputValid.value || hashActionLoading.value) return
    hashActionLoading.value = true
    try {
      const result = await adminAPI.riskControl.deleteFlaggedHash(flaggedHashInput.value)
      flaggedHashInput.value = ''
      await loadStatus(true)
      appStore.showSuccess(
        result.deleted
          ? t('admin.riskControl.flaggedHashDeleted')
          : t('admin.riskControl.flaggedHashNotFound'),
      )
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.flaggedHashDeleteFailed')))
    } finally {
      hashActionLoading.value = false
    }
  }

  async function clearFlaggedHashes() {
    if (hashActionLoading.value) return
    const confirmed = window.confirm(t('admin.riskControl.clearFlaggedHashesConfirm'))
    if (!confirmed) return
    hashActionLoading.value = true
    try {
      const result = await adminAPI.riskControl.clearFlaggedHashes()
      await loadStatus(true)
      appStore.showSuccess(t('admin.riskControl.flaggedHashesCleared', { count: result.deleted }))
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.flaggedHashesClearFailed')))
    } finally {
      hashActionLoading.value = false
    }
  }

  function openSettings() {
    activeSettingsTab.value = 'basic'
    settingsOpen.value = true
  }

  function reloadLogsFromFirstPage() {
    pagination.page = 1
    void loadLogs()
  }

  function onPageChange(page: number) {
    pagination.page = page
    void loadLogs()
  }

  function onPageSizeChange(pageSize: number) {
    pagination.page = 1
    pagination.page_size = pageSize
    void loadLogs()
  }

  function toggleClearApiKey() {
    configForm.clear_api_key = !configForm.clear_api_key
    if (configForm.clear_api_key) {
      configForm.api_keys_text = ''
      configForm.api_keys_mode = 'append'
      testedApiKeyStatuses.value = []
      pendingDeleteApiKeyHashes.value = []
    }
  }

  function setAPIKeysMode(mode: APIKeysWriteMode) {
    configForm.api_keys_mode = mode
    if (mode === 'replace') {
      pendingDeleteApiKeyHashes.value = []
    }
  }

  function setModelFilterType(type: ContentModerationModelFilterType) {
    configForm.model_filter_type = type
    if (type === 'all') {
      configForm.model_filter_models = []
    }
  }

  async function testApiKeys(useInputKeys: boolean) {
    const keys = useInputKeys ? parseApiKeys(configForm.api_keys_text) : []
    if (useInputKeys && keys.length === 0) {
      appStore.showError(t('admin.riskControl.apiKeyTestNoInput'))
      return
    }
    apiKeyTesting.value = true
    try {
      const result = await adminAPI.riskControl.testAPIKeys({
        api_keys: keys,
        base_url: configForm.base_url,
        model: configForm.model,
        timeout_ms: Number(configForm.timeout_ms) || 3000,
        proxy_id: configForm.proxy_id,
        prompt: moderationTestPrompt.value,
        images: moderationTestImages.value,
      })
      moderationTestResult.value = result.audit_result ?? null
      if (useInputKeys) {
        testedApiKeyStatuses.value = result.items.map((item) => ({ ...item, configured: false }))
      } else {
        mergeConfiguredAPIKeyStatuses(result.items)
        testedApiKeyStatuses.value = []
        await loadStatus(true)
      }
      appStore.showSuccess(t('admin.riskControl.apiKeyTestDone', { count: result.items.length }))
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.riskControl.apiKeyTestFailed')))
    } finally {
      apiKeyTesting.value = false
    }
  }

  function mergeConfiguredAPIKeyStatuses(items: ContentModerationAPIKeyStatus[]) {
    if (!hasModerationAuditInput.value || configForm.api_key_statuses.length === 0) {
      configForm.api_key_statuses = items
      return
    }
    const updates = new Map(items.map((item) => [item.key_hash, item]))
    configForm.api_key_statuses = configForm.api_key_statuses.map(
      (item) => updates.get(item.key_hash) ?? item,
    )
  }

  function toggleDeleteStoredApiKey(row: ContentModerationAPIKeyStatus) {
    if (!row.configured || !row.key_hash) return
    const index = pendingDeleteApiKeyHashes.value.indexOf(row.key_hash)
    if (index >= 0) {
      pendingDeleteApiKeyHashes.value.splice(index, 1)
      return
    }
    pendingDeleteApiKeyHashes.value.push(row.key_hash)
  }

  function isStoredApiKeyPendingDelete(row: ContentModerationAPIKeyStatus): boolean {
    return row.configured && row.key_hash !== '' && pendingDeleteApiKeyHashes.value.includes(row.key_hash)
  }

  function prunePendingDeleteAPIKeyHashes() {
    const currentHashes = new Set(savedApiKeyRows.value.map((row) => row.key_hash).filter(Boolean))
    pendingDeleteApiKeyHashes.value = pendingDeleteApiKeyHashes.value.filter((hash) =>
      currentHashes.has(hash),
    )
  }

  function clearModerationTestInput() {
    moderationTestPrompt.value = ''
    moderationTestImages.value = []
    moderationTestResult.value = null
  }

  function removeModerationTestImage(index: number) {
    moderationTestImages.value.splice(index, 1)
  }

  async function handleModerationImageUpload(event: Event) {
    const input = event.target as HTMLInputElement
    await addModerationTestFiles(input.files)
    input.value = ''
  }

  async function handleModerationImageDrop(event: DragEvent) {
    await addModerationTestFiles(event.dataTransfer?.files ?? null)
  }

  async function handleModerationImagePaste(event: ClipboardEvent) {
    const files = Array.from(event.clipboardData?.files ?? []).filter((file) =>
      file.type.startsWith('image/'),
    )
    if (files.length === 0) return
    event.preventDefault()
    await addModerationTestFiles(files)
  }

  async function addModerationTestFiles(files: FileList | File[] | null) {
    if (!files) return
    const items = Array.from(files).filter((file) => file.type.startsWith('image/'))
    for (const file of items) {
      if (moderationTestImages.value.length >= maxModerationTestImages) {
        appStore.showError(t('admin.riskControl.auditTestImageLimit', { count: maxModerationTestImages }))
        return
      }
      if (file.size > maxModerationTestImageSize) {
        appStore.showError(t('admin.riskControl.auditTestImageTooLarge'))
        continue
      }
      try {
        moderationTestImages.value.push(await fileToDataURL(file))
      } catch {
        appStore.showError(t('admin.riskControl.auditTestImageReadFailed'))
      }
    }
  }

  function fileToDataURL(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result || ''))
      reader.onerror = () => reject(reader.error)
      reader.readAsDataURL(file)
    })
  }

  function toggleGroup(groupID: string) {
    const index = configForm.group_ids.indexOf(groupID)
    if (index >= 0) {
      configForm.group_ids.splice(index, 1)
    } else {
      configForm.group_ids.push(groupID)
    }
  }

  function isGroupSelected(groupID: string): boolean {
    return configForm.group_ids.includes(groupID)
  }

  function modeLabel(mode: ModerationMode): string {
    const found = modeOptions.value.find((option) => option.value === mode)
    return found?.label ?? mode
  }

  function modeDescription(mode: ModerationMode): string {
    const descriptions: Record<ModerationMode, string> = {
      pre_block: t('admin.riskControl.modePreBlockDesc'),
      observe: t('admin.riskControl.modeObserveDesc'),
      off: t('admin.riskControl.modeOffDesc'),
    }
    return descriptions[mode] ?? ''
  }

  function resultLabel(row: ContentModerationLog): string {
    if (row.action === 'cyber_policy') return t('admin.riskControl.action.cyberPolicy')
    if (row.action === 'keyword_block') return t('admin.riskControl.action.keywordBlock')
    if (row.action === 'block') return t('admin.riskControl.action.block')
    if (row.action === 'error' || row.error) return t('admin.riskControl.action.error')
    if (row.flagged) return t('admin.riskControl.result.hit')
    return t('admin.riskControl.result.pass')
  }

  function resultBadgeClass(row: ContentModerationLog): string {
    if (row.action === 'block' || row.action === 'keyword_block' || row.action === 'cyber_policy')
      return 'views-admin-risk-control-view__state-19'
    if (row.action === 'error' || row.error) return 'views-admin-risk-control-view__state-20'
    if (row.flagged) return 'views-admin-risk-control-view__state-21'
    return 'views-admin-risk-control-view__state-22'
  }

  function workerSlotClass(state: WorkerSlotState): string {
    if (state === 'active') {
      return 'views-admin-risk-control-view__state-23'
    }
    if (state === 'idle') {
      return 'views-admin-risk-control-view__state-24'
    }
    return 'views-admin-risk-control-view__state-25'
  }

  function workerDotClass(state: WorkerSlotState): string {
    if (state === 'active') return 'status-fill--info'
    if (state === 'idle') return 'status-fill--success'
    return 'views-admin-risk-control-view__state-26'
  }

  function percent(value: number): string {
    if (!Number.isFinite(value)) return '-'
    return `${(value * 100).toFixed(1)}%`
  }

  function percentWidth(value: number): string {
    if (!Number.isFinite(value)) return '0%'
    return `${Math.min(100, Math.max(0, value * 100)).toFixed(1)}%`
  }

  function latencyText(value: number | null): string {
    if (value === null || value === undefined) return '-'
    return `${value} ms`
  }

  function apiKeyRowKey(row: ContentModerationAPIKeyStatus, index: number): string {
    return `${row.configured ? 'saved' : 'test'}-${row.key_hash || index}`
  }

  function apiKeyStatusLabel(statusValue: ContentModerationAPIKeyStatus['status']): string {
    const labels: Record<ContentModerationAPIKeyStatus['status'], string> = {
      ok: t('admin.riskControl.apiKeyStatusOk'),
      error: t('admin.riskControl.apiKeyStatusError'),
      frozen: t('admin.riskControl.apiKeyStatusFrozen'),
      unknown: t('admin.riskControl.apiKeyStatusUnknown'),
    }
    return labels[statusValue] ?? labels.unknown
  }

  function apiKeyStatusBadgeClass(statusValue: ContentModerationAPIKeyStatus['status']): string {
    const classes: Record<ContentModerationAPIKeyStatus['status'], string> = {
      ok: 'views-admin-risk-control-view__text-44',
      error: 'views-admin-risk-control-view__state-27',
      frozen: 'views-admin-risk-control-view__text-43',
      unknown: 'views-admin-risk-control-view__state-18',
    }
    return classes[statusValue] ?? classes.unknown
  }

  function apiKeyStatusDotClass(statusValue: ContentModerationAPIKeyStatus['status']): string {
    const classes: Record<ContentModerationAPIKeyStatus['status'], string> = {
      ok: 'status-fill--success',
      error: 'status-fill--warning',
      frozen: 'status-fill--danger',
      unknown: 'status-fill--neutral',
    }
    return classes[statusValue] ?? classes.unknown
  }

  function apiKeyStatusMeta(row: ContentModerationAPIKeyStatus): string {
    const parts: string[] = []
    parts.push(t('admin.riskControl.apiKeyFailureCount', { count: row.failure_count || 0 }))
    if (row.last_latency_ms > 0) {
      parts.push(t('admin.riskControl.apiKeyLatency', { ms: row.last_latency_ms }))
    }
    if (row.last_http_status > 0) {
      parts.push(t('admin.riskControl.apiKeyHTTPStatus', { status: row.last_http_status }))
    }
    if (row.frozen_until) {
      parts.push(t('admin.riskControl.apiKeyFrozenUntil', { time: formatDateTime(row.frozen_until) }))
    } else if (row.last_checked_at) {
      parts.push(t('admin.riskControl.apiKeyLastChecked', { time: formatDateTime(row.last_checked_at) }))
    } else {
      parts.push(t('admin.riskControl.apiKeyNotTested'))
    }
    return parts.join(' / ')
  }

  function parseApiKeys(value: string): string[] {
    return value
      .split(/\r?\n/)
      .map((item) => item.trim())
      .filter((item, index, arr) => item && arr.indexOf(item) === index)
  }

  function normalizeKeywordBlockingMode(value: unknown): KeywordBlockingMode {
    if (value === 'keyword_only' || value === 'api_only' || value === 'keyword_and_api') {
      return value
    }
    return 'keyword_and_api'
  }

  function normalizeModelFilter(value: unknown): ContentModerationModelFilter {
    if (!value || typeof value !== 'object') {
      return { type: 'all', models: [] }
    }
    const raw = value as Partial<ContentModerationModelFilter>
    const type = normalizeModelFilterType(raw.type)
    const models = type === 'all' ? [] : normalizeModelNames(raw.models)
    return { type, models }
  }

  function normalizeModelFilterType(value: unknown): ContentModerationModelFilterType {
    if (value === 'include' || value === 'exclude' || value === 'all') {
      return value
    }
    return 'all'
  }

  function normalizeModelNames(models: unknown): string[] {
    if (!Array.isArray(models)) return []
    const seen = new Set<string>()
    const out: string[] = []
    for (const item of models) {
      const model = String(item ?? '').trim()
      if (!model) continue
      const key = model.toLowerCase()
      if (seen.has(key)) continue
      seen.add(key)
      out.push(model)
    }
    return out
  }

  function buildModelFilterPayload(): ContentModerationModelFilter {
    const type = normalizeModelFilterType(configForm.model_filter_type)
    if (type === 'all') {
      return { type: 'all', models: [] }
    }
    return {
      type,
      models: normalizeModelNames(configForm.model_filter_models),
    }
  }

  function riskThresholdsFromConfig(
    thresholds: Record<string, number> | null | undefined,
  ): Record<string, number> {
    const out: Record<string, number> = { ...riskThresholdDefaults }
    for (const category of riskThresholdCategories) {
      const value = thresholds?.[category]
      if (Number.isFinite(value)) {
        out[category] = clampPercent(Number(value) * 100)
      }
    }
    return out
  }

  function buildRiskThresholdPayload(): Record<string, number> {
    const payload: Record<string, number> = {}
    for (const category of riskThresholdCategories) {
      payload[category] = Number((clampPercent(configForm.thresholds[category]) / 100).toFixed(4))
    }
    return payload
  }

  function resetRiskThresholds() {
    configForm.thresholds = { ...riskThresholdDefaults }
  }

  function clampPercent(value: unknown): number {
    const numeric = Number(value)
    if (!Number.isFinite(numeric)) {
      return 0
    }
    return Math.min(100, Math.max(0, numeric))
  }

  function formatThresholdPercent(value: number): string {
    return `${clampPercent(value).toFixed(1)}%`
  }

  function parseBlockedKeywords(value: string): string[] {
    const seen = new Set<string>()
    const out: string[] = []
    for (const line of value.split(/\r?\n/)) {
      const kw = line.trim()
      if (!kw) continue
      const key = kw.toLowerCase()
      if (seen.has(key)) continue
      seen.add(key)
      out.push(kw)
    }
    return out
  }

  function violationCountText(row: ContentModerationLog): string {
    if (!row.flagged) return '-'
    if (row.violation_count === 0) return t('admin.riskControl.violationNotCounted')
    return t('admin.riskControl.violationCount', { count: row.violation_count || 1 })
  }

  function normalizeDateTimeLocal(value: string): string | undefined {
    if (!value) return undefined
    const date = new Date(value)
    if (Number.isNaN(date.getTime())) return undefined
    return date.toISOString()
  }

  function formatDateTime(value: string): string {
    return formatDateTimeValue(value) || '-'
  }

  function formatNumber(value: number): string {
    return new Intl.NumberFormat().format(value)
  }

  onMounted(() => {
    void loadAll()
    statusTimer = window.setInterval(() => {
      void loadStatus(true)
    }, 15000)
  })

  onUnmounted(() => {
    if (statusTimer !== null) {
      window.clearInterval(statusTimer)
      statusTimer = null
    }
  })

  const $ = ui.bindings({
    statusLoading,
    loadStatus,
    t,
    openSettings,
    loading,
    loadAll,
    overviewItems,
    modeLabel,
    status,
    configForm,
    preBlockMetricItems,
    preBlockAPIKeyLoadSummaryText,
    preBlockAPIKeyLoads,
    apiKeyStatusDotClass,
    formatNumber,
    preBlockAPIKeyLoadWidth,
    showPreBlockRuntimeCard,
    formatDateTime,
    queueUsagePercent,
    queueUsageStyle,
    workerSlots,
    workerSlotClass,
    workerDotClass,
    showWorkerRuntimeCard,
    logsLoading,
    loadLogs,
    modelFilterSummary,
    modelFilterPreviewModels,
    hiddenModelFilterModelCount,
    resultOptions,
    reloadLogsFromFirstPage,
    filters,
    groupFilterOptions,
    endpointOptions,
    logs,
    resultBadgeClass,
    resultLabel,
    percent,
    violationCountText,
    unbanningUserID,
    unbanUser,
    canUnbanRow,
    latencyText,
    inputSummaryText,
    openInputDetail,
    pagination,
    onPageChange,
    onPageSizeChange,
    settingsOpen,
    saving,
    saveConfig,
    settingsTabs,
    activeSettingsTab,
    modeOptions,
    modeDescription,
    proxies,
    apiKeyTesting,
    inputApiKeyCount,
    testApiKeys,
    effectiveStoredApiKeyCount,
    pendingDeletedApiKeyCount,
    storedApiKeyTestButtonText,
    toggleClearApiKey,
    apiKeysModeHint,
    setAPIKeysMode,
    apiKeysPlaceholder,
    handleModerationImagePaste,
    clearModerationTestInput,
    moderationTestPrompt,
    moderationTestImages,
    moderationTestResult,
    handleModerationImageDrop,
    handleModerationImageUpload,
    removeModerationTestImage,
    apiKeyRows,
    apiKeyRowsExpanded,
    visibleApiKeyRows,
    apiKeyRowKey,
    isStoredApiKeyPendingDelete,
    apiKeyStatusMeta,
    apiKeyStatusBadgeClass,
    apiKeyStatusLabel,
    toggleDeleteStoredApiKey,
    hiddenApiKeyRowCount,
    canToggleApiKeyRows,
    percentWidth,
    moderationScoreRows,
    groupSearch,
    filteredGroups,
    isGroupSelected,
    toggleGroup,
    modelFilterOptions,
    setModelFilterType,
    modelFilterModelCount,
    hashActionLoading,
    clearFlaggedHashes,
    flaggedHashInput,
    isFlaggedHashInputValid,
    deleteFlaggedHash,
    resetRiskThresholds,
    riskThresholdRows,
    formatThresholdPercent,
    keywordNotice,
    keywordBlockingModeOptions,
    blockedKeywordCount,
    blockedKeywordMax,
    inputDetailRow,
    closeInputDetail,
    inputDetailText,
  })
  return () => (
    <AppLayout
      {...ui.props({
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    type: 'button',
                    className: 'views-admin-risk-control-view__action btn btn-secondary',
                    disabled: $.statusLoading,
                    onClick: () => {
                      $.loadStatus(false)
                    },
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'refresh',
                        size: 'sm',
                        className: $.statusLoading ? 'views-admin-risk-control-view__icon-7' : '',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.riskControl.refreshStatus'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    type: 'button',
                    className: 'views-admin-risk-control-view__action btn btn-primary',
                    onClick: $.openSettings,
                  })}
                >
                  {<Icon {...ui.props({ name: 'cog', size: 'sm' })} />}{' '}
                  {ui.text($.t('admin.riskControl.openSettings'))}
                </LiquidButton>
              }
            </>
          ),
        },
      })}
    >
      {
        <div className="views-admin-risk-control-view__panel">
          {$.loading ? (
            <LoadingState {...ui.props({ variant: 'page' })} />
          ) : (
            <>
              {<RiskControlSystemSettings />}
              {<ModerationEngineSettings {...ui.props({ onSaved: $.loadAll })} />}
              {
                <div className="views-admin-risk-control-view__panel-6">
                  {ui.list($.overviewItems, (item) => (
                    <div key={item.key} className="views-admin-risk-control-view__panel-7">
                      {
                        <div className="views-admin-risk-control-view__panel-8">
                          {
                            <div
                              {...ui.dom({
                                className: ['views-admin-risk-control-view__panel-9', item.iconClass],
                              })}
                            >
                              {<Icon {...ui.props({ name: item.icon, size: 'sm' })} />}
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-10">
                              {
                                <div className="views-admin-risk-control-view__panel-11">
                                  {
                                    <p className="views-admin-risk-control-view__description-2">
                                      {ui.text(item.label)}
                                    </p>
                                  }
                                  {item.badge ? (
                                    <span
                                      {...ui.dom({
                                        className: ['views-admin-risk-control-view__text', item.badgeClass],
                                      })}
                                    >
                                      {ui.text(item.badge)}
                                    </span>
                                  ) : null}
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-12">
                                  {
                                    <p className="views-admin-risk-control-view__description-3">
                                      {ui.text(item.value)}
                                    </p>
                                  }
                                  {item.meta ? (
                                    <p className="views-admin-risk-control-view__description-4">
                                      {ui.text(item.meta)}
                                    </p>
                                  ) : null}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ))}
                </div>
              }
              {$.showPreBlockRuntimeCard ? (
                <div data-test="pre-block-runtime-cards" className="views-admin-risk-control-view__panel-13">
                  {
                    <div data-test="pre-block-sync-card" className="card">
                      {
                        <div className="views-admin-risk-control-view__panel-14">
                          {
                            <div>
                              {
                                <h2 className="views-admin-risk-control-view__heading-2">
                                  {ui.text($.t('admin.riskControl.preBlockSyncStatus'))}
                                </h2>
                              }
                              {
                                <p className="views-admin-risk-control-view__description">
                                  {ui.text($.t('admin.riskControl.preBlockSyncHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <span className="views-admin-risk-control-view__text-2">
                              {ui.text($.modeLabel($.status?.mode ?? $.configForm.mode))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-15 card-body">
                          {
                            <div
                              data-test="pre-block-metric-grid"
                              className="views-admin-risk-control-view__panel-16"
                            >
                              {ui.list($.preBlockMetricItems, (item) => (
                                <div
                                  key={item.key}
                                  {...ui.dom({
                                    className: ['views-admin-risk-control-view__panel-17', item.class],
                                  })}
                                >
                                  {
                                    <p className="views-admin-risk-control-view__description-5">
                                      {ui.text(item.label)}
                                    </p>
                                  }
                                  {
                                    <p
                                      {...ui.dom({
                                        className: [
                                          'views-admin-risk-control-view__description-6',
                                          item.valueClass,
                                        ],
                                      })}
                                    >
                                      {ui.text(item.value)}
                                    </p>
                                  }
                                  {item.meta ? (
                                    <p className="views-admin-risk-control-view__description-7">
                                      {ui.text(item.meta)}
                                    </p>
                                  ) : null}
                                </div>
                              ))}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-test="pre-block-api-key-load-card" className="card">
                      {
                        <div className="views-admin-risk-control-view__panel-14">
                          {
                            <div>
                              {
                                <h2 className="views-admin-risk-control-view__heading-2">
                                  {ui.text($.t('admin.riskControl.preBlockAPIKeyLoad'))}
                                </h2>
                              }
                              {
                                <p className="views-admin-risk-control-view__description">
                                  {ui.text($.t('admin.riskControl.preBlockAPIKeyLoadHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <span className="views-admin-risk-control-view__text-2">
                              {ui.text($.preBlockAPIKeyLoadSummaryText)}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-15 card-body">
                          {$.preBlockAPIKeyLoads.length > 0 ? (
                            <div
                              data-test="pre-block-api-key-load-list"
                              className="views-admin-risk-control-view__panel-18"
                            >
                              {ui.list($.preBlockAPIKeyLoads, (item) => (
                                <div
                                  key={item.key_hash || item.index}
                                  className="views-admin-risk-control-view__panel-19"
                                >
                                  {
                                    <div className="views-admin-risk-control-view__panel-20">
                                      {
                                        <div className="views-admin-risk-control-view__panel-21">
                                          {
                                            <div className="views-admin-risk-control-view__panel-22">
                                              {
                                                <span className="views-admin-risk-control-view__text-3">
                                                  {'#'}
                                                  {ui.text(item.index + 1)}
                                                </span>
                                              }
                                              {
                                                <span className="views-admin-risk-control-view__text-4">
                                                  {ui.text(item.masked || '-')}
                                                </span>
                                              }
                                              {
                                                <span
                                                  {...ui.dom({
                                                    className: [
                                                      'views-admin-risk-control-view__text-5',
                                                      $.apiKeyStatusDotClass(item.status),
                                                    ],
                                                  })}
                                                />
                                              }
                                            </div>
                                          }
                                          {
                                            <p className="views-admin-risk-control-view__description-8">
                                              {ui.text(
                                                $.t('admin.riskControl.preBlockAPIKeyTotals', {
                                                  total: $.formatNumber(item.total),
                                                  success: $.formatNumber(item.success),
                                                  errors: $.formatNumber(item.errors),
                                                }),
                                              )}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div className="views-admin-risk-control-view__panel-23">
                                          {
                                            <div>
                                              {
                                                <p>
                                                  {ui.text($.t('admin.riskControl.preBlockKeyActiveShort'))}
                                                </p>
                                              }
                                              {
                                                <p className="views-admin-risk-control-view__description-9">
                                                  {ui.text($.formatNumber(item.active))}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <div>
                                              {
                                                <p>
                                                  {ui.text($.t('admin.riskControl.preBlockKeyTotalShort'))}
                                                </p>
                                              }
                                              {
                                                <p className="views-admin-risk-control-view__description-10">
                                                  {ui.text($.formatNumber(item.total))}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <div>
                                              {<p>{ui.text($.t('admin.riskControl.preBlockKeyAvgShort'))}</p>}
                                              {
                                                <p className="views-admin-risk-control-view__description-10">
                                                  {ui.text($.formatNumber(item.avg_latency_ms))}
                                                  {' ms'}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <div>
                                              {
                                                <p>
                                                  {ui.text($.t('admin.riskControl.preBlockKeyLastShort'))}
                                                </p>
                                              }
                                              {
                                                <p className="views-admin-risk-control-view__description-10">
                                                  {ui.text($.formatNumber(item.last_latency_ms))}
                                                  {' ms'}
                                                </p>
                                              }
                                            </div>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <div className="views-admin-risk-control-view__panel-24">
                                      {
                                        <div
                                          {...ui.dom({
                                            className: 'views-admin-risk-control-view__panel-25',
                                            style: {
                                              width: $.preBlockAPIKeyLoadWidth(item.total),
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                </div>
                              ))}
                            </div>
                          ) : (
                            <p className="views-admin-risk-control-view__description-11">
                              {ui.text($.t('admin.riskControl.preBlockAPIKeyLoadEmpty'))}
                            </p>
                          )}
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.showWorkerRuntimeCard ? (
                <div className="card">
                  {
                    <div className="views-admin-risk-control-view__panel-14">
                      {
                        <div>
                          {
                            <h2 className="views-admin-risk-control-view__heading-2">
                              {ui.text($.t('admin.riskControl.workerStatus'))}
                            </h2>
                          }
                          {
                            <p className="views-admin-risk-control-view__description">
                              {ui.text($.t('admin.riskControl.workerStatusHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-26">
                          {<span>{ui.text($.t('admin.riskControl.autoRefresh'))}</span>}
                          {$.status?.last_cleanup_at ? (
                            <span>
                              {ui.text(
                                $.t('admin.riskControl.lastCleanup', {
                                  time: $.formatDateTime($.status.last_cleanup_at),
                                }),
                              )}
                            </span>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-risk-control-view__panel-27 card-body">
                      {
                        <div className="views-admin-risk-control-view__panel-28">
                          {
                            <div className="views-admin-risk-control-view__panel-29">
                              {
                                <div className="views-admin-risk-control-view__panel-30">
                                  {
                                    <div>
                                      {
                                        <p className="views-admin-risk-control-view__description-12">
                                          {ui.text($.t('admin.riskControl.queueUsage'))}
                                        </p>
                                      }
                                      {
                                        <p className="views-admin-risk-control-view__description-8">
                                          {ui.text($.formatNumber($.status?.queue_length ?? 0))}
                                          {' / '}
                                          {ui.text(
                                            $.formatNumber($.status?.queue_size ?? $.configForm.queue_size),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <span className="views-admin-risk-control-view__text-6">
                                      {ui.text($.queueUsagePercent)}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-31">
                                  {
                                    <div
                                      {...ui.dom({
                                        className: 'views-admin-risk-control-view__panel-32',
                                        style: $.queueUsageStyle,
                                      })}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-33">
                              {
                                <div className="views-admin-risk-control-view__panel-34">
                                  {
                                    <p className="views-admin-risk-control-view__description-5">
                                      {ui.text($.t('admin.riskControl.activeWorkers'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-13">
                                      {ui.text($.status?.active_workers ?? 0)}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-35">
                                  {
                                    <p className="views-admin-risk-control-view__description-5">
                                      {ui.text($.t('admin.riskControl.idleWorkers'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-14">
                                      {ui.text($.status?.idle_workers ?? $.configForm.worker_count)}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-34">
                                  {
                                    <p className="views-admin-risk-control-view__description-5">
                                      {ui.text($.t('admin.riskControl.processed'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-13">
                                      {ui.text($.formatNumber($.status?.processed ?? 0))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-34">
                                  {
                                    <p className="views-admin-risk-control-view__description-5">
                                      {ui.text($.t('admin.riskControl.droppedErrors'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-13">
                                      {ui.text(
                                        $.formatNumber(($.status?.dropped ?? 0) + ($.status?.errors ?? 0)),
                                      )}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-risk-control-view__panel-36">
                              {
                                <div>
                                  {
                                    <p className="views-admin-risk-control-view__description-12">
                                      {ui.text($.t('admin.riskControl.workerPool'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-8">
                                      {ui.text(
                                        $.t('admin.riskControl.workerPoolMeta', {
                                          active: $.status?.active_workers ?? 0,
                                          idle: $.status?.idle_workers ?? $.configForm.worker_count,
                                          total: $.status?.worker_count ?? $.configForm.worker_count,
                                        }),
                                      )}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <span className="views-admin-risk-control-view__text-7">
                                  {ui.text($.modeLabel($.status?.mode ?? $.configForm.mode))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-37">
                              {ui.list($.workerSlots, (worker) => (
                                <div
                                  key={worker.id}
                                  {...ui.dom({
                                    className: [
                                      'views-admin-risk-control-view__panel-38',
                                      $.workerSlotClass(worker.state),
                                    ],
                                    title: worker.label,
                                  })}
                                >
                                  {
                                    <span className="views-admin-risk-control-view__text-8">
                                      {'#'}
                                      {ui.text(worker.id)}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'views-admin-risk-control-view__text-9',
                                          $.workerDotClass(worker.state),
                                        ],
                                      })}
                                    />
                                  }
                                </div>
                              ))}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {
                <div className="card">
                  {
                    <div className="views-admin-risk-control-view__panel-39">
                      {
                        <div className="views-admin-risk-control-view__panel-40">
                          {
                            <div>
                              {
                                <h2 className="views-admin-risk-control-view__heading-2">
                                  {ui.text($.t('admin.riskControl.records'))}
                                </h2>
                              }
                              {
                                <p className="views-admin-risk-control-view__description">
                                  {ui.text($.t('admin.riskControl.recordsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                type: 'button',
                                className: 'views-admin-risk-control-view__action btn btn-secondary',
                                disabled: $.logsLoading,
                                onClick: $.loadLogs,
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'refresh',
                                    size: 'sm',
                                    className: $.logsLoading ? 'views-admin-risk-control-view__icon-7' : '',
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('admin.riskControl.refresh'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-41">
                          {
                            <div className="views-admin-risk-control-view__panel-42">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'filter',
                                    size: 'sm',
                                    className: 'views-admin-risk-control-view__icon',
                                  })}
                                />
                              }
                              {
                                <span className="views-admin-risk-control-view__text-10">
                                  {ui.text($.t('admin.riskControl.modelFilter'))}
                                </span>
                              }
                              {
                                <span className="views-admin-risk-control-view__text-11">
                                  {ui.text($.modelFilterSummary)}
                                </span>
                              }
                            </div>
                          }
                          {$.modelFilterPreviewModels.length > 0 ? (
                            <div className="views-admin-risk-control-view__panel-43">
                              {ui.list($.modelFilterPreviewModels, (model) => (
                                <span key={model} className="views-admin-risk-control-view__text-12">
                                  {ui.text(model)}
                                </span>
                              ))}
                              {$.hiddenModelFilterModelCount > 0 ? (
                                <span className="views-admin-risk-control-view__text-13">
                                  {' +'}
                                  {ui.text($.hiddenModelFilterModelCount)}
                                </span>
                              ) : null}
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-44">
                          {
                            <Select
                              {...ui.props({
                                options: $.resultOptions,
                                onChange: $.reloadLogsFromFirstPage,
                                modelValue: $.filters.result,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.result = $next
                                },
                              })}
                            />
                          }
                          {
                            <Select
                              {...ui.props({
                                options: $.groupFilterOptions,
                                onChange: $.reloadLogsFromFirstPage,
                                modelValue: $.filters.group_id,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.group_id = $next
                                },
                              })}
                            />
                          }
                          {
                            <Select
                              {...ui.props({
                                options: $.endpointOptions,
                                onChange: $.reloadLogsFromFirstPage,
                                modelValue: $.filters.endpoint,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.endpoint = $next
                                },
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'search',
                                  className: 'input',
                                  placeholder: $.t('admin.riskControl.filters.search'),
                                  onKeyUp: ui.event(['enter'], $.reloadLogsFromFirstPage),
                                },
                                ui.control(
                                  'input',
                                  'search',
                                  $.filters.search,
                                  ($next: any) => {
                                    $.filters.search = $next
                                  },
                                  ['trim'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <DateTimePicker
                              {...ui.props({
                                type: 'datetime-local',
                                className: 'input',
                                title: $.t('admin.riskControl.filters.from'),
                                onChange: $.reloadLogsFromFirstPage,
                                modelValue: $.filters.from,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.from = $next
                                },
                              })}
                            />
                          }
                          {
                            <DateTimePicker
                              {...ui.props({
                                type: 'datetime-local',
                                className: 'input',
                                title: $.t('admin.riskControl.filters.to'),
                                onChange: $.reloadLogsFromFirstPage,
                                modelValue: $.filters.to,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.to = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-risk-control-view__panel-45">
                      {
                        <table className="views-admin-risk-control-view__table">
                          {
                            <thead className="views-admin-risk-control-view__header">
                              {
                                <tr>
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.time'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.group'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.user'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.apiKey'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.endpoint'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.result'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.highest'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.actionMeta'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.latency'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-risk-control-view__heading-3">
                                      {ui.text($.t('admin.riskControl.table.input'))}
                                    </th>
                                  }
                                </tr>
                              }
                            </thead>
                          }
                          {
                            <tbody className="views-admin-risk-control-view__body">
                              {$.logsLoading ? (
                                <tr>
                                  {
                                    <td
                                      {...ui.dom({
                                        colSpan: '10',
                                        className: 'views-admin-risk-control-view__cell',
                                      })}
                                    >
                                      {ui.text($.t('common.loading'))}
                                    </td>
                                  }
                                </tr>
                              ) : $.logs.length === 0 ? (
                                <tr>
                                  {
                                    <td
                                      {...ui.dom({
                                        colSpan: '10',
                                        className: 'views-admin-risk-control-view__cell',
                                      })}
                                    >
                                      {ui.text($.t('admin.riskControl.emptyLogs'))}
                                    </td>
                                  }
                                </tr>
                              ) : (
                                ui.list($.logs, (row) => (
                                  <tr key={row.id} className="views-admin-risk-control-view__row">
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {ui.text($.formatDateTime(row.created_at))}
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {ui.text(row.group_name || '-')}
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {<div>{ui.text(row.user_email || '-')}</div>}
                                        {row.user_id ? (
                                          <div className="views-admin-risk-control-view__panel-46">
                                            {'UID '}
                                            {ui.text(row.user_id)}
                                          </div>
                                        ) : null}
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {ui.text(row.api_key_name || '-')}
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {<div>{ui.text(row.endpoint || '-')}</div>}
                                        {
                                          <div className="views-admin-risk-control-view__panel-46">
                                            {ui.text(row.provider || '-')}
                                            {' / '}
                                            {ui.text(row.model || '-')}
                                          </div>
                                        }
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-3">
                                        {
                                          <span
                                            {...ui.dom({
                                              className: [
                                                'views-admin-risk-control-view__text-14',
                                                $.resultBadgeClass(row),
                                              ],
                                            })}
                                          >
                                            {ui.text($.resultLabel(row))}
                                          </span>
                                        }
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {<div>{ui.text(row.highest_category || '-')}</div>}
                                        {
                                          <div className="views-admin-risk-control-view__panel-46">
                                            {ui.text($.percent(row.highest_score))}
                                          </div>
                                        }
                                        {row.matched_keyword ? (
                                          <div
                                            {...ui.dom({
                                              className: 'views-admin-risk-control-view__panel-47',
                                              title:
                                                $.t('admin.riskControl.matchedKeyword') +
                                                ': ' +
                                                row.matched_keyword,
                                            })}
                                          >
                                            {ui.text($.t('admin.riskControl.matchedKeyword'))}
                                            {': '}
                                            {ui.text(row.matched_keyword)}
                                          </div>
                                        ) : null}
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {<div>{ui.text($.violationCountText(row))}</div>}
                                        {
                                          <div className="views-admin-risk-control-view__panel-46">
                                            {ui.text(
                                              row.email_sent
                                                ? $.t('admin.riskControl.emailSent')
                                                : $.t('admin.riskControl.emailNotSent'),
                                            )}{' '}
                                            {row.auto_banned ? (
                                              <span>
                                                {' / '}
                                                {ui.text($.t('admin.riskControl.autoBanned'))}
                                              </span>
                                            ) : null}
                                          </div>
                                        }
                                        {$.canUnbanRow(row) ? (
                                          <LiquidButton
                                            {...ui.props({
                                              variant: 'ghost',
                                              type: 'button',
                                              className: 'views-admin-risk-control-view__action-2',
                                              disabled: $.unbanningUserID === row.user_id,
                                              onClick: () => {
                                                $.unbanUser(row)
                                              },
                                            })}
                                          >
                                            {
                                              <Icon
                                                {...ui.props({
                                                  name: 'checkCircle',
                                                  size: 'xs',
                                                  className:
                                                    $.unbanningUserID === row.user_id
                                                      ? 'views-admin-risk-control-view__icon-7'
                                                      : '',
                                                })}
                                              />
                                            }{' '}
                                            {ui.text(
                                              $.unbanningUserID === row.user_id
                                                ? $.t('common.processing')
                                                : $.t('admin.riskControl.unbanUser'),
                                            )}
                                          </LiquidButton>
                                        ) : null}
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-2">
                                        {<div>{ui.text($.latencyText(row.upstream_latency_ms))}</div>}
                                        {row.queue_delay_ms !== null && row.queue_delay_ms !== undefined ? (
                                          <div className="views-admin-risk-control-view__panel-46">
                                            {ui.text(
                                              $.t('admin.riskControl.queueDelay', {
                                                ms: row.queue_delay_ms,
                                              }),
                                            )}
                                          </div>
                                        ) : null}
                                      </td>
                                    }
                                    {
                                      <td className="views-admin-risk-control-view__cell-4">
                                        {
                                          <LiquidButton
                                            {...ui.props({
                                              variant: 'ghost',
                                              type: 'button',
                                              className: 'views-admin-risk-control-view__action-3',
                                              title: $.inputSummaryText(row),
                                              onClick: () => {
                                                $.openInputDetail(row)
                                              },
                                            })}
                                          >
                                            {
                                              <span className="views-admin-risk-control-view__text-15">
                                                {ui.text($.inputSummaryText(row))}
                                              </span>
                                            }
                                            {
                                              <Icon
                                                {...ui.props({
                                                  name: 'eye',
                                                  size: 'xs',
                                                  className: 'views-admin-risk-control-view__icon-2',
                                                })}
                                              />
                                            }
                                          </LiquidButton>
                                        }
                                      </td>
                                    }
                                  </tr>
                                ))
                              )}
                            </tbody>
                          }
                        </table>
                      }
                    </div>
                  }
                  {$.pagination.total > 0 ? (
                    <Pagination
                      {...ui.props({
                        page: $.pagination.page,
                        total: $.pagination.total,
                        pageSize: $.pagination.page_size,
                        onUpdatePage: $.onPageChange,
                        onUpdatePageSize: $.onPageSizeChange,
                      })}
                    />
                  ) : null}
                </div>
              }
            </>
          )}
          {
            <BaseDialog
              {...ui.props({
                show: $.settingsOpen,
                title: $.t('admin.riskControl.settingsTitle'),
                width: 'extra-wide',
                onClose: () => {
                  $.settingsOpen = false
                },
                slots: {
                  footer: () => (
                    <div className="views-admin-risk-control-view__panel-105">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            type: 'button',
                            className: 'btn btn-secondary',
                            onClick: () => {
                              $.settingsOpen = false
                            },
                          })}
                        >
                          {ui.text($.t('common.cancel'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            type: 'button',
                            className: 'views-admin-risk-control-view__action btn btn-primary',
                            disabled: $.saving,
                            onClick: $.saveConfig,
                          })}
                        >
                          {$.saving ? (
                            <Icon
                              {...ui.props({
                                name: 'refresh',
                                size: 'sm',
                                className: 'views-admin-risk-control-view__icon-7',
                              })}
                            />
                          ) : (
                            <Icon {...ui.props({ name: 'check', size: 'sm' })} />
                          )}{' '}
                          {ui.text($.saving ? $.t('common.saving') : $.t('admin.riskControl.saveConfig'))}
                        </LiquidButton>
                      }
                    </div>
                  ),
                },
              })}
            >
              {
                <div className="views-admin-risk-control-view__panel">
                  {
                    <div className="views-admin-risk-control-view__panel-48">
                      {ui.list($.settingsTabs, (tab) => (
                        <LiquidButton
                          key={tab.id}
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'views-admin-risk-control-view__action-4',
                              $.activeSettingsTab === tab.id
                                ? 'views-admin-risk-control-view__action-15'
                                : 'views-admin-risk-control-view__action-16',
                            ],
                            onClick: () => {
                              $.activeSettingsTab = tab.id
                            },
                          })}
                        >
                          {ui.text(tab.label)}
                        </LiquidButton>
                      ))}
                    </div>
                  }
                  {$.activeSettingsTab === 'basic' ? (
                    <div className="views-admin-risk-control-view__panel-49">
                      {
                        <div className="views-admin-risk-control-view__panel-50">
                          {
                            <div className="views-admin-risk-control-view__panel-51">
                              {
                                <div>
                                  {
                                    <p className="views-admin-risk-control-view__description-12">
                                      {ui.text($.t('admin.riskControl.enabled'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-8">
                                      {ui.text($.t('admin.riskControl.enabledHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    modelValue: $.configForm.enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.mode'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    options: $.modeOptions,
                                    modelValue: $.configForm.mode,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.mode = $next
                                    },
                                  })}
                                />
                              }
                              {
                                <p className="views-admin-risk-control-view__description-15">
                                  {ui.text($.modeDescription($.configForm.mode))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.baseUrl'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'url',
                                      className: 'input',
                                      placeholder: 'https://api.openai.com',
                                    },
                                    ui.control(
                                      'input',
                                      'url',
                                      $.configForm.base_url,
                                      ($next: any) => {
                                        $.configForm.base_url = $next
                                      },
                                      ['trim'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.model'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className: 'input',
                                      placeholder: 'omni-moderation-latest',
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.configForm.model,
                                      ($next: any) => {
                                        $.configForm.model = $next
                                      },
                                      ['trim'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.timeoutMs'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'number', min: '500', max: '30000', className: 'input' },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.configForm.timeout_ms,
                                      ($next: any) => {
                                        $.configForm.timeout_ms = $next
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
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.retryCount'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'number', min: '0', max: '5', className: 'input' },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.configForm.retry_count,
                                      ($next: any) => {
                                        $.configForm.retry_count = $next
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
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.sampleRate'))}
                                </label>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-52">
                                  {
                                    <input
                                      {...ui.dom(
                                        {
                                          type: 'number',
                                          min: '0',
                                          max: '100',
                                          step: '1',
                                          className: 'views-admin-risk-control-view__field input',
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.configForm.sample_rate,
                                          ($next: any) => {
                                            $.configForm.sample_rate = $next
                                          },
                                          ['number'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {<span className="views-admin-risk-control-view__text-16">{'%'}</span>}
                                </div>
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.proxy'))}
                                </label>
                              }
                              {
                                <ProxySelector
                                  {...ui.props({
                                    proxies: $.proxies,
                                    modelValue: $.configForm.proxy_id,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.proxy_id = $next
                                    },
                                  })}
                                />
                              }
                              {
                                <p className="views-admin-risk-control-view__description-15">
                                  {ui.text($.t('admin.riskControl.proxyHint'))}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-53">
                          {
                            <div className="views-admin-risk-control-view__panel-54">
                              {
                                <div className="views-admin-risk-control-view__panel-55">
                                  {
                                    <span className="views-admin-risk-control-view__text-17">
                                      {<Icon {...ui.props({ name: 'key', size: 'md' })} />}
                                    </span>
                                  }
                                  {
                                    <div>
                                      {
                                        <label className="views-admin-risk-control-view__text-6">
                                          {ui.text($.t('admin.riskControl.apiKeys'))}
                                        </label>
                                      }
                                      {
                                        <p className="views-admin-risk-control-view__description-16">
                                          {ui.text(
                                            $.t('admin.riskControl.apiKeysHint', {
                                              count: $.configForm.api_key_count,
                                            }),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-5">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'outline',
                                        type: 'button',
                                        className: 'views-admin-risk-control-view__action btn btn-secondary',
                                        disabled:
                                          $.apiKeyTesting ||
                                          $.inputApiKeyCount === 0 ||
                                          $.configForm.clear_api_key,
                                        onClick: () => {
                                          $.testApiKeys(true)
                                        },
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: 'beaker',
                                            size: 'sm',
                                            className: $.apiKeyTesting
                                              ? 'views-admin-risk-control-view__icon-8'
                                              : '',
                                          })}
                                        />
                                      }{' '}
                                      {ui.text(
                                        $.apiKeyTesting
                                          ? $.t('admin.riskControl.testingApiKeys')
                                          : $.t('admin.riskControl.testInputApiKeys'),
                                      )}
                                    </LiquidButton>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'outline',
                                        type: 'button',
                                        className: 'views-admin-risk-control-view__action btn btn-secondary',
                                        disabled:
                                          $.apiKeyTesting ||
                                          $.effectiveStoredApiKeyCount === 0 ||
                                          $.pendingDeletedApiKeyCount > 0 ||
                                          $.configForm.clear_api_key ||
                                          $.configForm.api_keys_mode === 'replace',
                                        onClick: () => {
                                          $.testApiKeys(false)
                                        },
                                      })}
                                    >
                                      {<Icon {...ui.props({ name: 'shield', size: 'sm' })} />}{' '}
                                      {ui.text($.storedApiKeyTestButtonText)}
                                    </LiquidButton>
                                  }
                                  {$.configForm.api_key_configured ? (
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'outline',
                                        type: 'button',
                                        className: 'views-admin-risk-control-view__action btn btn-secondary',
                                        onClick: $.toggleClearApiKey,
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: $.configForm.clear_api_key ? 'x' : 'trash',
                                            size: 'sm',
                                          })}
                                        />
                                      }{' '}
                                      {ui.text(
                                        $.configForm.clear_api_key
                                          ? $.t('admin.riskControl.keepApiKey')
                                          : $.t('admin.riskControl.clearApiKey'),
                                      )}
                                    </LiquidButton>
                                  ) : null}
                                </div>
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-56">
                              {
                                <div className="views-admin-risk-control-view__panel-57">
                                  {
                                    <div className="views-admin-risk-control-view__panel-58">
                                      {
                                        <div className="views-admin-risk-control-view__panel-59">
                                          {
                                            <span className="views-admin-risk-control-view__text-18">
                                              {ui.text($.t('admin.riskControl.apiKeysWriteMode'))}
                                            </span>
                                          }
                                          {
                                            <span className="views-admin-risk-control-view__text-19">
                                              {ui.text($.apiKeysModeHint)}
                                            </span>
                                          }
                                        </div>
                                      }
                                      {
                                        <div className="views-admin-risk-control-view__panel-60">
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                variant: 'ghost',
                                                type: 'button',
                                                className: [
                                                  'views-admin-risk-control-view__action-5',
                                                  $.configForm.api_keys_mode === 'append'
                                                    ? 'views-admin-risk-control-view__action-17'
                                                    : 'views-admin-risk-control-view__action-18',
                                                ],
                                                disabled: $.configForm.clear_api_key,
                                                onClick: () => {
                                                  $.setAPIKeysMode('append')
                                                },
                                              })}
                                            >
                                              {ui.text($.t('admin.riskControl.apiKeysModeAppend'))}
                                            </LiquidButton>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                variant: 'ghost',
                                                type: 'button',
                                                className: [
                                                  'views-admin-risk-control-view__action-5',
                                                  $.configForm.api_keys_mode === 'replace'
                                                    ? 'views-admin-risk-control-view__action-19'
                                                    : 'views-admin-risk-control-view__action-18',
                                                ],
                                                disabled: $.configForm.clear_api_key,
                                                onClick: () => {
                                                  $.setAPIKeysMode('replace')
                                                },
                                              })}
                                            >
                                              {ui.text($.t('admin.riskControl.apiKeysModeReplace'))}
                                            </LiquidButton>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <textarea
                                      {...ui.dom(
                                        {
                                          className: 'views-admin-risk-control-view__field-2 input',
                                          placeholder: $.apiKeysPlaceholder,
                                          autoComplete: 'new-password',
                                          disabled: $.configForm.clear_api_key,
                                        },
                                        ui.control(
                                          'textarea',
                                          '',
                                          $.configForm.api_keys_text,
                                          ($next: any) => {
                                            $.configForm.api_keys_text = $next
                                          },
                                          [],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <div className="views-admin-risk-control-view__panel-61">
                                      {
                                        <span className="views-admin-risk-control-view__text-20">
                                          {ui.text(
                                            $.t('admin.riskControl.inputApiKeyCount', {
                                              count: $.inputApiKeyCount,
                                            }),
                                          )}
                                        </span>
                                      }
                                      {$.configForm.api_key_configured ? (
                                        <span className="views-admin-risk-control-view__text-20">
                                          {ui.text(
                                            $.t('admin.riskControl.storedApiKeyCount', {
                                              count: $.configForm.api_key_count,
                                            }),
                                          )}
                                        </span>
                                      ) : null}
                                      {$.configForm.clear_api_key ? (
                                        <span className="views-admin-risk-control-view__text-21">
                                          {ui.text($.t('admin.riskControl.apiKeyWillClear'))}
                                        </span>
                                      ) : $.pendingDeletedApiKeyCount > 0 ? (
                                        <span className="views-admin-risk-control-view__text-22">
                                          {ui.text(
                                            $.t('admin.riskControl.apiKeyPendingDeleteCount', {
                                              count: $.pendingDeletedApiKeyCount,
                                            }),
                                          )}
                                        </span>
                                      ) : null}
                                      {$.configForm.api_keys_mode === 'replace' ? (
                                        <span className="views-admin-risk-control-view__text-22">
                                          {ui.text($.t('admin.riskControl.apiKeysReplaceWarning'))}
                                        </span>
                                      ) : null}
                                    </div>
                                  }
                                  {
                                    <div
                                      {...ui.dom({
                                        className: 'views-admin-risk-control-view__panel-62',
                                        onPaste: $.handleModerationImagePaste,
                                      })}
                                    >
                                      {
                                        <div className="views-admin-risk-control-view__panel-36">
                                          {
                                            <div>
                                              {
                                                <p className="views-admin-risk-control-view__text-6">
                                                  {ui.text($.t('admin.riskControl.auditTestInput'))}
                                                </p>
                                              }
                                              {
                                                <p className="views-admin-risk-control-view__description-8">
                                                  {ui.text($.t('admin.riskControl.auditTestInputHint'))}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {$.moderationTestPrompt ||
                                          $.moderationTestImages.length > 0 ||
                                          $.moderationTestResult ? (
                                            <LiquidButton
                                              {...ui.props({
                                                variant: 'ghost',
                                                type: 'button',
                                                className: 'views-admin-risk-control-view__action-6',
                                                onClick: $.clearModerationTestInput,
                                              })}
                                            >
                                              {<Icon {...ui.props({ name: 'x', size: 'xs' })} />}{' '}
                                              {ui.text($.t('admin.riskControl.clearAuditTest'))}
                                            </LiquidButton>
                                          ) : null}
                                        </div>
                                      }
                                      {
                                        <textarea
                                          {...ui.dom(
                                            {
                                              className: 'views-admin-risk-control-view__field-3 input',
                                              placeholder: $.t(
                                                'admin.riskControl.auditTestPromptPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'textarea',
                                              '',
                                              $.moderationTestPrompt,
                                              ($next: any) => {
                                                $.moderationTestPrompt = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <div
                                          {...ui.dom({
                                            className: 'views-admin-risk-control-view__panel-63',
                                            onDragOver: ui.event(['prevent'], () => {}),
                                            onDrop: ui.event(['prevent'], $.handleModerationImageDrop),
                                          })}
                                        >
                                          {
                                            <div className="views-admin-risk-control-view__panel-64">
                                              {
                                                <div className="views-admin-risk-control-view__panel-65">
                                                  {
                                                    <Icon
                                                      {...ui.props({
                                                        name: 'upload',
                                                        size: 'md',
                                                        className: 'views-admin-risk-control-view__icon-3',
                                                      })}
                                                    />
                                                  }
                                                  {
                                                    <div>
                                                      {
                                                        <p className="views-admin-risk-control-view__description-17">
                                                          {ui.text($.t('admin.riskControl.auditTestImages'))}
                                                        </p>
                                                      }
                                                      {
                                                        <p className="views-admin-risk-control-view__description-8">
                                                          {ui.text(
                                                            $.t('admin.riskControl.auditTestImagesHint'),
                                                          )}
                                                        </p>
                                                      }
                                                    </div>
                                                  }
                                                </div>
                                              }
                                              {
                                                <label className="views-admin-risk-control-view__label btn btn-secondary">
                                                  {<Icon {...ui.props({ name: 'plus', size: 'sm' })} />}{' '}
                                                  {ui.text($.t('admin.riskControl.addAuditTestImage'))}{' '}
                                                  {
                                                    <input
                                                      {...ui.dom({
                                                        type: 'file',
                                                        accept: 'image/*',
                                                        multiple: true,
                                                        className: 'views-admin-risk-control-view__field-4',
                                                        onNativeChange: $.handleModerationImageUpload,
                                                      })}
                                                    />
                                                  }
                                                </label>
                                              }
                                            </div>
                                          }
                                          {$.moderationTestImages.length > 0 ? (
                                            <div className="views-admin-risk-control-view__panel-66">
                                              {ui.list($.moderationTestImages, (image, index) => (
                                                <div
                                                  key={image.slice(0, 64) + index}
                                                  className="views-admin-risk-control-view__panel-67"
                                                >
                                                  {
                                                    <img
                                                      {...ui.dom({
                                                        src: image,
                                                        alt: '',
                                                        className: 'views-admin-risk-control-view__image',
                                                      })}
                                                    />
                                                  }
                                                  {
                                                    <LiquidButton
                                                      {...ui.props({
                                                        variant: 'ghost',
                                                        type: 'button',
                                                        className: 'views-admin-risk-control-view__action-7',
                                                        onClick: () => {
                                                          $.removeModerationTestImage(index)
                                                        },
                                                      })}
                                                    >
                                                      {
                                                        <Icon
                                                          {...ui.props({
                                                            name: 'x',
                                                            size: 'xs',
                                                            strokeWidth: 2,
                                                          })}
                                                        />
                                                      }
                                                    </LiquidButton>
                                                  }
                                                </div>
                                              ))}
                                            </div>
                                          ) : null}
                                        </div>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-62">
                                  {
                                    <div className="views-admin-risk-control-view__panel-68">
                                      {
                                        <div className="views-admin-risk-control-view__panel-21">
                                          {
                                            <p className="views-admin-risk-control-view__text-6">
                                              {ui.text($.t('admin.riskControl.apiKeyHealth'))}
                                            </p>
                                          }
                                          {
                                            <p className="views-admin-risk-control-view__description-8">
                                              {ui.text($.t('admin.riskControl.apiKeyFreezeRule'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <span className="views-admin-risk-control-view__text-23">
                                          {ui.text(
                                            $.t('admin.riskControl.apiKeyRows', {
                                              count: $.apiKeyRows.length,
                                            }),
                                          )}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {$.apiKeyRows.length === 0 ? (
                                    <div className="views-admin-risk-control-view__panel-69">
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: 'infoCircle',
                                            size: 'lg',
                                            className: 'views-admin-risk-control-view__icon-4',
                                          })}
                                        />
                                      }
                                      {
                                        <p className="views-admin-risk-control-view__description-18">
                                          {ui.text($.t('admin.riskControl.apiKeyHealthEmpty'))}
                                        </p>
                                      }
                                      {
                                        <p className="views-admin-risk-control-view__description-8">
                                          {ui.text($.t('admin.riskControl.apiKeyHealthEmptyHint'))}
                                        </p>
                                      }
                                    </div>
                                  ) : (
                                    <div className="views-admin-risk-control-view__panel-70">
                                      {
                                        <div
                                          {...ui.dom({
                                            className: [
                                              'views-admin-risk-control-view__panel-70',
                                              $.apiKeyRowsExpanded
                                                ? 'views-admin-risk-control-view__panel-112'
                                                : '',
                                            ],
                                          })}
                                        >
                                          {ui.list($.visibleApiKeyRows, (row, index) => (
                                            <div
                                              key={$.apiKeyRowKey(row, index)}
                                              {...ui.dom({
                                                className: [
                                                  'views-admin-risk-control-view__panel-71',
                                                  $.isStoredApiKeyPendingDelete(row)
                                                    ? 'views-admin-risk-control-view__panel-113'
                                                    : 'views-admin-risk-control-view__panel-114',
                                                ],
                                              })}
                                            >
                                              {
                                                <div className="views-admin-risk-control-view__panel-72">
                                                  {
                                                    <div className="views-admin-risk-control-view__panel-21">
                                                      {
                                                        <div className="views-admin-risk-control-view__panel-73">
                                                          {
                                                            <span className="views-admin-risk-control-view__text-24">
                                                              {ui.text(row.masked || '-')}
                                                            </span>
                                                          }
                                                          {
                                                            <span
                                                              {...ui.dom({
                                                                className: [
                                                                  'views-admin-risk-control-view__text-25',
                                                                  row.configured
                                                                    ? 'views-admin-risk-control-view__action-15'
                                                                    : 'views-admin-risk-control-view__text-42',
                                                                ],
                                                              })}
                                                            >
                                                              {ui.text(
                                                                $.isStoredApiKeyPendingDelete(row)
                                                                  ? $.t(
                                                                      'admin.riskControl.apiKeyPendingDelete',
                                                                    )
                                                                  : row.configured
                                                                    ? $.t(
                                                                        'admin.riskControl.apiKeyConfigured',
                                                                      )
                                                                    : $.t(
                                                                        'admin.riskControl.apiKeyTemporary',
                                                                      ),
                                                              )}
                                                            </span>
                                                          }
                                                        </div>
                                                      }
                                                      {
                                                        <p className="views-admin-risk-control-view__description-19">
                                                          {ui.text($.apiKeyStatusMeta(row))}
                                                        </p>
                                                      }
                                                    </div>
                                                  }
                                                  {
                                                    <div className="views-admin-risk-control-view__panel-74">
                                                      {
                                                        <span
                                                          {...ui.dom({
                                                            className: [
                                                              'views-admin-risk-control-view__text-26',
                                                              $.apiKeyStatusBadgeClass(row.status),
                                                            ],
                                                          })}
                                                        >
                                                          {
                                                            <span
                                                              {...ui.dom({
                                                                className: [
                                                                  'views-admin-risk-control-view__text-27',
                                                                  $.apiKeyStatusDotClass(row.status),
                                                                ],
                                                              })}
                                                            />
                                                          }{' '}
                                                          {ui.text($.apiKeyStatusLabel(row.status))}
                                                        </span>
                                                      }
                                                      {row.configured && !$.configForm.clear_api_key ? (
                                                        <LiquidButton
                                                          {...ui.props({
                                                            variant: 'ghost',
                                                            type: 'button',
                                                            className:
                                                              'views-admin-risk-control-view__action-8',
                                                            title: $.isStoredApiKeyPendingDelete(row)
                                                              ? $.t('admin.riskControl.undoDeleteApiKey')
                                                              : $.t('admin.riskControl.deleteApiKey'),
                                                            onClick: () => {
                                                              $.toggleDeleteStoredApiKey(row)
                                                            },
                                                          })}
                                                        >
                                                          {
                                                            <Icon
                                                              {...ui.props({
                                                                name: $.isStoredApiKeyPendingDelete(row)
                                                                  ? 'refresh'
                                                                  : 'trash',
                                                                size: 'xs',
                                                              })}
                                                            />
                                                          }
                                                        </LiquidButton>
                                                      ) : null}
                                                    </div>
                                                  }
                                                </div>
                                              }
                                              {row.last_error ? (
                                                <p className="views-admin-risk-control-view__description-20">
                                                  {ui.text(row.last_error)}
                                                </p>
                                              ) : null}
                                            </div>
                                          ))}
                                        </div>
                                      }
                                      {$.canToggleApiKeyRows ? (
                                        <div className="views-admin-risk-control-view__panel-75">
                                          {
                                            <span className="views-admin-risk-control-view__text-28">
                                              {ui.text(
                                                $.apiKeyRowsExpanded
                                                  ? $.t('admin.riskControl.apiKeyRowsExpanded', {
                                                      count: $.apiKeyRows.length,
                                                    })
                                                  : $.t('admin.riskControl.apiKeyRowsCollapsed', {
                                                      count: $.hiddenApiKeyRowCount,
                                                    }),
                                              )}
                                            </span>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                variant: 'ghost',
                                                type: 'button',
                                                className: 'views-admin-risk-control-view__action-9',
                                                onClick: () => {
                                                  $.apiKeyRowsExpanded = !$.apiKeyRowsExpanded
                                                },
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    name: $.apiKeyRowsExpanded ? 'chevronUp' : 'chevronDown',
                                                    size: 'xs',
                                                  })}
                                                />
                                              }{' '}
                                              {ui.text(
                                                $.apiKeyRowsExpanded
                                                  ? $.t('admin.riskControl.collapseApiKeyRows')
                                                  : $.t('admin.riskControl.expandApiKeyRows'),
                                              )}
                                            </LiquidButton>
                                          }
                                        </div>
                                      ) : null}
                                    </div>
                                  )}
                                  {$.moderationTestResult ? (
                                    <div className="views-admin-risk-control-view__panel-76">
                                      {
                                        <div className="views-admin-risk-control-view__panel-77">
                                          {
                                            <div>
                                              {
                                                <p className="views-admin-risk-control-view__text-6">
                                                  {ui.text($.t('admin.riskControl.auditTestResult'))}
                                                </p>
                                              }
                                              {
                                                <p className="views-admin-risk-control-view__description-8">
                                                  {ui.text(
                                                    $.t('admin.riskControl.auditTestHighest', {
                                                      category:
                                                        $.moderationTestResult.highest_category || '-',
                                                      score: $.percent($.moderationTestResult.highest_score),
                                                    }),
                                                  )}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <span
                                              {...ui.dom({
                                                className: [
                                                  'views-admin-risk-control-view__text-29',
                                                  $.moderationTestResult.flagged
                                                    ? 'views-admin-risk-control-view__text-43'
                                                    : 'views-admin-risk-control-view__text-44',
                                                ],
                                              })}
                                            >
                                              {ui.text(
                                                $.moderationTestResult.flagged
                                                  ? $.t('admin.riskControl.auditTestFlagged')
                                                  : $.t('admin.riskControl.auditTestPassed'),
                                              )}
                                            </span>
                                          }
                                        </div>
                                      }
                                      {
                                        <div className="views-admin-risk-control-view__panel-78">
                                          {
                                            <div className="views-admin-risk-control-view__panel-79">
                                              {
                                                <span>
                                                  {ui.text($.t('admin.riskControl.auditTestComposite'))}
                                                </span>
                                              }
                                              {
                                                <span className="views-admin-risk-control-view__text-30">
                                                  {ui.text($.percent($.moderationTestResult.composite_score))}
                                                </span>
                                              }
                                            </div>
                                          }
                                          {
                                            <div className="views-admin-risk-control-view__panel-80">
                                              {
                                                <div
                                                  {...ui.dom({
                                                    className: [
                                                      'views-admin-risk-control-view__panel-81',
                                                      $.moderationTestResult.flagged
                                                        ? 'views-admin-risk-control-view__panel-115'
                                                        : 'views-admin-risk-control-view__panel-116',
                                                    ],
                                                    style: {
                                                      width: $.percentWidth(
                                                        $.moderationTestResult.composite_score,
                                                      ),
                                                    },
                                                  })}
                                                />
                                              }
                                            </div>
                                          }
                                        </div>
                                      }
                                      {
                                        <div className="views-admin-risk-control-view__panel-82">
                                          {ui.list($.moderationScoreRows, (score) => (
                                            <div key={score.category}>
                                              {
                                                <div className="views-admin-risk-control-view__panel-83">
                                                  {
                                                    <span className="views-admin-risk-control-view__text-31">
                                                      {ui.text(score.category)}
                                                    </span>
                                                  }
                                                  {
                                                    <span className="views-admin-risk-control-view__text-32">
                                                      {ui.text($.percent(score.score))}
                                                      {' / '}
                                                      {ui.text($.percent(score.threshold))}
                                                    </span>
                                                  }
                                                </div>
                                              }
                                              {
                                                <div className="views-admin-risk-control-view__panel-84">
                                                  {
                                                    <div
                                                      {...ui.dom({
                                                        className: [
                                                          'views-admin-risk-control-view__panel-81',
                                                          score.hit
                                                            ? 'views-admin-risk-control-view__panel-115'
                                                            : 'views-admin-risk-control-view__panel-117',
                                                        ],
                                                        style: {
                                                          width: $.percentWidth(score.score),
                                                        },
                                                      })}
                                                    />
                                                  }
                                                </div>
                                              }
                                            </div>
                                          ))}
                                        </div>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : $.activeSettingsTab === 'scope' ? (
                    <div className="views-admin-risk-control-view__panel-49">
                      {
                        <div className="views-admin-risk-control-view__panel-4">
                          {
                            <div>
                              {
                                <h3 className="views-admin-risk-control-view__heading-4">
                                  {ui.text($.t('admin.riskControl.groupScope'))}
                                </h3>
                              }
                              {
                                <p className="views-admin-risk-control-view__description">
                                  {ui.text($.t('admin.riskControl.groupScopeHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-85">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: [
                                      'views-admin-risk-control-view__action-10',
                                      $.configForm.all_groups
                                        ? 'views-admin-risk-control-view__action-20'
                                        : 'views-admin-risk-control-view__action-21',
                                    ],
                                    onClick: () => {
                                      $.configForm.all_groups = true
                                    },
                                  })}
                                >
                                  {ui.text($.t('admin.riskControl.allGroups'))}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: [
                                      'views-admin-risk-control-view__action-10',
                                      !$.configForm.all_groups
                                        ? 'views-admin-risk-control-view__action-20'
                                        : 'views-admin-risk-control-view__action-21',
                                    ],
                                    onClick: () => {
                                      $.configForm.all_groups = false
                                    },
                                  })}
                                >
                                  {ui.text($.t('admin.riskControl.selectedGroups'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      }
                      {!$.configForm.all_groups ? (
                        <div className="views-admin-risk-control-view__panel-28">
                          {
                            <div className="views-admin-risk-control-view__panel-52">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'search',
                                    size: 'sm',
                                    className: 'views-admin-risk-control-view__icon-5',
                                  })}
                                />
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'search',
                                      className: 'views-admin-risk-control-view__field-5 input',
                                      placeholder: $.t('admin.riskControl.searchGroups'),
                                    },
                                    ui.control(
                                      'input',
                                      'search',
                                      $.groupSearch,
                                      ($next: any) => {
                                        $.groupSearch = $next
                                      },
                                      ['trim'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-86">
                              {ui.list($.filteredGroups, (group) => (
                                <LiquidButton
                                  key={group.id}
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: [
                                      'views-admin-risk-control-view__action-11',
                                      $.isGroupSelected(group.id)
                                        ? 'views-admin-risk-control-view__action-22'
                                        : 'views-admin-risk-control-view__action-23',
                                    ],
                                    onClick: () => {
                                      $.toggleGroup(group.id)
                                    },
                                  })}
                                >
                                  {
                                    <span className="views-admin-risk-control-view__panel-21">
                                      {
                                        <span className="views-admin-risk-control-view__text-33">
                                          {ui.text(group.name)}
                                        </span>
                                      }
                                      {
                                        <span className="views-admin-risk-control-view__text-34">
                                          {ui.text(group.platform)}
                                        </span>
                                      }
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'views-admin-risk-control-view__text-35',
                                          $.isGroupSelected(group.id)
                                            ? 'views-admin-risk-control-view__text-45'
                                            : 'views-admin-risk-control-view__text-46',
                                        ],
                                      })}
                                    >
                                      {<Icon {...ui.props({ name: 'check', size: 'xs', strokeWidth: 2 })} />}
                                    </span>
                                  }
                                </LiquidButton>
                              ))}
                              {$.filteredGroups.length === 0 ? (
                                <p className="views-admin-risk-control-view__description-21">
                                  {ui.text($.t('admin.riskControl.noGroups'))}
                                </p>
                              ) : null}
                            </div>
                          }
                        </div>
                      ) : null}
                      {
                        <div className="views-admin-risk-control-view__panel-87">
                          {
                            <div className="views-admin-risk-control-view__panel-88">
                              {
                                <div>
                                  {
                                    <h3 className="views-admin-risk-control-view__heading-4">
                                      {ui.text($.t('admin.riskControl.modelFilter'))}
                                    </h3>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description">
                                      {ui.text($.t('admin.riskControl.modelFilterHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <span className="views-admin-risk-control-view__text-36">
                                  {ui.text($.modelFilterSummary)}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-89">
                              {ui.list($.modelFilterOptions, (option) => (
                                <LiquidButton
                                  key={option.value}
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: [
                                      'views-admin-risk-control-view__action-12',
                                      $.configForm.model_filter_type === option.value
                                        ? 'views-admin-risk-control-view__action-24'
                                        : 'views-admin-risk-control-view__action-23',
                                    ],
                                    onClick: () => {
                                      $.setModelFilterType(option.value)
                                    },
                                  })}
                                >
                                  {
                                    <div className="views-admin-risk-control-view__panel-90">
                                      {
                                        <span className="views-admin-risk-control-view__text-8">
                                          {ui.text(option.label)}
                                        </span>
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            className: [
                                              'views-admin-risk-control-view__text-37',
                                              $.configForm.model_filter_type === option.value
                                                ? 'views-admin-risk-control-view__text-45'
                                                : 'views-admin-risk-control-view__text-46',
                                            ],
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({ name: 'check', size: 'xs', strokeWidth: 2 })}
                                            />
                                          }
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-19">
                                      {ui.text(option.description)}
                                    </p>
                                  }
                                </LiquidButton>
                              ))}
                            </div>
                          }
                          {$.configForm.model_filter_type !== 'all' ? (
                            <div className="views-admin-risk-control-view__panel-70">
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.modelFilterModels'))}
                                </label>
                              }
                              {
                                <ModelWhitelistSelector
                                  {...ui.props({
                                    modelValue: $.configForm.model_filter_models,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.model_filter_models = $next
                                    },
                                  })}
                                />
                              }
                              {
                                <p className="views-admin-risk-control-view__description-5">
                                  {ui.text(
                                    $.t('admin.riskControl.modelFilterModelCount', {
                                      count: $.modelFilterModelCount,
                                    }),
                                  )}
                                </p>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  ) : $.activeSettingsTab === 'runtime' ? (
                    <div className="views-admin-risk-control-view__panel-50">
                      {
                        <div>
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.riskControl.workerCount'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                { type: 'number', min: '1', max: '32', className: 'input' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.configForm.worker_count,
                                  ($next: any) => {
                                    $.configForm.worker_count = $next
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
                        <div>
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.riskControl.queueSize'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                { type: 'number', min: '100', max: '100000', className: 'input' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.configForm.queue_size,
                                  ($next: any) => {
                                    $.configForm.queue_size = $next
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
                        <div className="views-admin-risk-control-view__panel-91">
                          {
                            <div>
                              {
                                <p className="views-admin-risk-control-view__description-12">
                                  {ui.text($.t('admin.riskControl.recordNonHits'))}
                                </p>
                              }
                              {
                                <p className="views-admin-risk-control-view__description-8">
                                  {ui.text($.t('admin.riskControl.recordNonHitsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                modelValue: $.configForm.record_non_hits,
                                onUpdateModelValue: ($next: any) => {
                                  $.configForm.record_non_hits = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-92">
                          {
                            <div className="views-admin-risk-control-view__panel-93">
                              {
                                <div>
                                  {
                                    <p className="views-admin-risk-control-view__description-12">
                                      {ui.text($.t('admin.riskControl.preHashCheck'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-8">
                                      {ui.text($.t('admin.riskControl.preHashCheckHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    modelValue: $.configForm.pre_hash_check_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.pre_hash_check_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-94">
                              {
                                <div className="views-admin-risk-control-view__panel-95">
                                  {
                                    <div>
                                      {
                                        <p className="views-admin-risk-control-view__description-12">
                                          {ui.text(
                                            $.t('admin.riskControl.flaggedHashCount', {
                                              count: $.formatNumber($.status?.flagged_hash_count ?? 0),
                                            }),
                                          )}
                                        </p>
                                      }
                                      {
                                        <p className="views-admin-risk-control-view__description-8">
                                          {ui.text($.t('admin.riskControl.flaggedHashHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'outline',
                                        type: 'button',
                                        className:
                                          'views-admin-risk-control-view__action-13 btn btn-secondary',
                                        disabled:
                                          $.hashActionLoading || ($.status?.flagged_hash_count ?? 0) === 0,
                                        onClick: $.clearFlaggedHashes,
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: 'trash',
                                            size: 'sm',
                                            className: $.hashActionLoading
                                              ? 'views-admin-risk-control-view__icon-8'
                                              : '',
                                          })}
                                        />
                                      }{' '}
                                      {ui.text($.t('admin.riskControl.clearFlaggedHashes'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-96">
                                  {
                                    <input
                                      {...ui.dom(
                                        {
                                          type: 'text',
                                          className: 'views-admin-risk-control-view__field-6 input',
                                          placeholder: $.t('admin.riskControl.flaggedHashPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.flaggedHashInput,
                                          ($next: any) => {
                                            $.flaggedHashInput = $next
                                          },
                                          ['trim'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'outline',
                                        type: 'button',
                                        className:
                                          'views-admin-risk-control-view__action-14 btn btn-secondary',
                                        disabled: $.hashActionLoading || !$.isFlaggedHashInputValid,
                                        onClick: $.deleteFlaggedHash,
                                      })}
                                    >
                                      {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}{' '}
                                      {ui.text($.t('admin.riskControl.deleteFlaggedHash'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : $.activeSettingsTab === 'response' ? (
                    <div className="views-admin-risk-control-view__panel-49">
                      {
                        <div className="views-admin-risk-control-view__panel-50">
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.blockStatus'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'number', min: '400', max: '599', className: 'input' },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.configForm.block_status,
                                      ($next: any) => {
                                        $.configForm.block_status = $next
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
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.blockMessage'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'text', className: 'input' },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.configForm.block_message,
                                      ($next: any) => {
                                        $.configForm.block_message = $next
                                      },
                                      ['trim'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-51">
                              {
                                <div>
                                  {
                                    <p className="views-admin-risk-control-view__description-12">
                                      {ui.text($.t('admin.riskControl.emailOnHit'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-8">
                                      {ui.text($.t('admin.riskControl.emailOnHitHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    modelValue: $.configForm.email_on_hit,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.email_on_hit = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-51">
                              {
                                <div>
                                  {
                                    <p className="views-admin-risk-control-view__description-12">
                                      {ui.text($.t('admin.riskControl.autoBan'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-8">
                                      {ui.text($.t('admin.riskControl.autoBanHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    modelValue: $.configForm.auto_ban_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.auto_ban_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-91">
                              {
                                <div>
                                  {
                                    <p className="views-admin-risk-control-view__description-12">
                                      {ui.text($.t('admin.riskControl.cyberPolicyExcludeBan'))}
                                    </p>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-8">
                                      {ui.text($.t('admin.riskControl.cyberPolicyExcludeBanHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    modelValue: $.configForm.cyber_policy_exclude_from_ban_count,
                                    onUpdateModelValue: ($next: any) => {
                                      $.configForm.cyber_policy_exclude_from_ban_count = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.banThreshold'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'number', min: '1', max: '1000', className: 'input' },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.configForm.ban_threshold,
                                      ($next: any) => {
                                        $.configForm.ban_threshold = $next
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
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.riskControl.violationWindowHours'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'number', min: '1', max: '8760', className: 'input' },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.configForm.violation_window_hours,
                                      ($next: any) => {
                                        $.configForm.violation_window_hours = $next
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
                    </div>
                  ) : $.activeSettingsTab === 'riskThresholds' ? (
                    <div className="views-admin-risk-control-view__panel-49">
                      {
                        <div className="views-admin-risk-control-view__panel-40">
                          {
                            <div>
                              {
                                <h3 className="views-admin-risk-control-view__heading-4">
                                  {ui.text($.t('admin.riskControl.riskThresholds'))}
                                </h3>
                              }
                              {
                                <p className="views-admin-risk-control-view__description">
                                  {ui.text($.t('admin.riskControl.riskThresholdsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                type: 'button',
                                className: 'views-admin-risk-control-view__action-14 btn btn-secondary',
                                onClick: $.resetRiskThresholds,
                              })}
                            >
                              {<Icon {...ui.props({ name: 'refresh', size: 'sm' })} />}{' '}
                              {ui.text($.t('admin.riskControl.riskThresholdReset'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-97">
                          {ui.list($.riskThresholdRows, (row) => (
                            <div key={row.category} className="views-admin-risk-control-view__panel-98">
                              {
                                <div className="views-admin-risk-control-view__panel-77">
                                  {
                                    <div className="views-admin-risk-control-view__panel-21">
                                      {
                                        <label
                                          {...ui.dom({
                                            className: 'views-admin-risk-control-view__text-33',
                                            htmlFor: `risk-threshold-${row.category}`,
                                          })}
                                        >
                                          {ui.text(row.category)}
                                        </label>
                                      }
                                      {
                                        <p className="views-admin-risk-control-view__description-8">
                                          {ui.text(
                                            $.t('admin.riskControl.riskThresholdDefault', {
                                              value: $.formatThresholdPercent(row.defaultValue),
                                            }),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <span className="views-admin-risk-control-view__text-38">
                                      {ui.text($.formatThresholdPercent(row.value))}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-risk-control-view__panel-78">
                                  {
                                    <label
                                      {...ui.dom({
                                        className: 'views-admin-risk-control-view__field-4',
                                        htmlFor: `risk-threshold-${row.category}`,
                                      })}
                                    >
                                      {ui.text($.t('admin.riskControl.riskThresholdPercent'))}
                                    </label>
                                  }
                                  {
                                    <div className="views-admin-risk-control-view__panel-52">
                                      {
                                        <input
                                          {...ui.dom(
                                            {
                                              id: `risk-threshold-${row.category}`,
                                              'data-test': `risk-threshold-${row.category}`,
                                              type: 'number',
                                              min: '0',
                                              max: '100',
                                              step: '0.1',
                                              className: 'views-admin-risk-control-view__field-7 input',
                                            },
                                            ui.control(
                                              'input',
                                              'number',
                                              $.configForm.thresholds[row.category],
                                              ($next: any) => {
                                                $.configForm.thresholds[row.category] = $next
                                              },
                                              ['number'],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {<span className="views-admin-risk-control-view__text-16">{'%'}</span>}
                                    </div>
                                  }
                                </div>
                              }
                            </div>
                          ))}
                        </div>
                      }
                    </div>
                  ) : $.activeSettingsTab === 'keywords' ? (
                    <div className="views-admin-risk-control-view__panel-49">
                      {
                        <div
                          {...ui.dom({
                            className: ['views-admin-risk-control-view__panel-99', $.keywordNotice.toneClass],
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                name: $.keywordNotice.icon,
                                size: 'md',
                                className: $.keywordNotice.iconClass,
                              })}
                            />
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-100">
                              {
                                <p
                                  {...ui.dom({
                                    className: [
                                      'views-admin-risk-control-view__text-10',
                                      $.keywordNotice.titleClass,
                                    ],
                                  })}
                                >
                                  {ui.text($.keywordNotice.title)}
                                </p>
                              }
                              {
                                <p className="views-admin-risk-control-view__description-8">
                                  {ui.text($.keywordNotice.description)}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-70">
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.riskControl.keywordBlockingMode'))}
                            </label>
                          }
                          {
                            <div className="views-admin-risk-control-view__panel-101">
                              {ui.list($.keywordBlockingModeOptions, (option) => (
                                <LiquidButton
                                  key={option.value}
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: [
                                      'views-admin-risk-control-view__action-12',
                                      $.configForm.keyword_blocking_mode === option.value
                                        ? 'views-admin-risk-control-view__action-24'
                                        : 'views-admin-risk-control-view__action-23',
                                    ],
                                    onClick: () => {
                                      $.configForm.keyword_blocking_mode = option.value
                                    },
                                  })}
                                >
                                  {
                                    <div className="views-admin-risk-control-view__panel-90">
                                      {
                                        <span className="views-admin-risk-control-view__text-8">
                                          {ui.text(option.label)}
                                        </span>
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            className: [
                                              'views-admin-risk-control-view__text-37',
                                              $.configForm.keyword_blocking_mode === option.value
                                                ? 'views-admin-risk-control-view__text-45'
                                                : 'views-admin-risk-control-view__text-46',
                                            ],
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({ name: 'check', size: 'xs', strokeWidth: 2 })}
                                            />
                                          }
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <p className="views-admin-risk-control-view__description-19">
                                      {ui.text(option.description)}
                                    </p>
                                  }
                                </LiquidButton>
                              ))}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-risk-control-view__panel-102">
                              {
                                <label className="views-admin-risk-control-view__label-2 input-label">
                                  {ui.text($.t('admin.riskControl.blockedKeywords'))}
                                </label>
                              }
                              {
                                <span className="views-admin-risk-control-view__text-39">
                                  {ui.text(
                                    $.t('admin.riskControl.blockedKeywordCount', {
                                      count: $.blockedKeywordCount,
                                    }),
                                  )}
                                </span>
                              }
                            </div>
                          }
                          {
                            <textarea
                              {...ui.dom(
                                {
                                  className: 'views-admin-risk-control-view__field-8 input',
                                  placeholder: $.t('admin.riskControl.blockedKeywordsPlaceholder'),
                                  disabled: $.configForm.keyword_blocking_mode === 'api_only',
                                },
                                ui.control(
                                  'textarea',
                                  '',
                                  $.configForm.blocked_keywords_text,
                                  ($next: any) => {
                                    $.configForm.blocked_keywords_text = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="views-admin-risk-control-view__description-22">
                              {ui.text(
                                $.t('admin.riskControl.blockedKeywordsLimit', {
                                  max: $.blockedKeywordMax,
                                }),
                              )}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  ) : (
                    <div className="views-admin-risk-control-view__panel-50">
                      {
                        <div>
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.riskControl.hitRetentionDays'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                { type: 'number', min: '1', max: '3650', className: 'input' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.configForm.hit_retention_days,
                                  ($next: any) => {
                                    $.configForm.hit_retention_days = $next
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
                        <div>
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.riskControl.nonHitRetentionDays'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                { type: 'number', min: '1', max: '3', className: 'input' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.configForm.non_hit_retention_days,
                                  ($next: any) => {
                                    $.configForm.non_hit_retention_days = $next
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
                        <div className="views-admin-risk-control-view__panel-103">
                          {
                            <div className="views-admin-risk-control-view__panel-104">
                              {
                                <Icon
                                  {...ui.props({
                                    name: 'database',
                                    size: 'md',
                                    className: 'views-admin-risk-control-view__icon-6',
                                  })}
                                />
                              }
                              {
                                <span>
                                  {ui.text(
                                    $.t('admin.riskControl.cleanupStats', {
                                      hit: $.status?.last_cleanup_deleted_hit ?? 0,
                                      nonHit: $.status?.last_cleanup_deleted_non_hit ?? 0,
                                    }),
                                  )}
                                </span>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  )}
                </div>
              }
            </BaseDialog>
          }
          {
            <BaseDialog
              {...ui.props({
                show: $.inputDetailRow !== null,
                title: $.t('admin.riskControl.inputDetailTitle'),
                width: 'wide',
                onClose: $.closeInputDetail,
                slots: {
                  footer: () => (
                    <div className="views-admin-risk-control-view__panel-111">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            type: 'button',
                            className: 'btn btn-secondary',
                            onClick: $.closeInputDetail,
                          })}
                        >
                          {ui.text($.t('common.close'))}
                        </LiquidButton>
                      }
                    </div>
                  ),
                },
              })}
            >
              {$.inputDetailRow ? (
                <div className="views-admin-risk-control-view__panel-49">
                  {
                    <div className="views-admin-risk-control-view__panel-106">
                      {
                        <div className="views-admin-risk-control-view__panel-107">
                          {
                            <p className="views-admin-risk-control-view__description-23">
                              {ui.text($.t('admin.riskControl.table.time'))}
                            </p>
                          }
                          {
                            <p className="views-admin-risk-control-view__description-24">
                              {ui.text($.formatDateTime($.inputDetailRow.created_at))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-107">
                          {
                            <p className="views-admin-risk-control-view__description-23">
                              {ui.text($.t('admin.riskControl.table.user'))}
                            </p>
                          }
                          {
                            <p className="views-admin-risk-control-view__description-24">
                              {ui.text($.inputDetailRow.user_email || '-')}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-107">
                          {
                            <p className="views-admin-risk-control-view__description-23">
                              {ui.text($.t('admin.riskControl.table.result'))}
                            </p>
                          }
                          {
                            <span
                              {...ui.dom({
                                className: [
                                  'views-admin-risk-control-view__text-40',
                                  $.resultBadgeClass($.inputDetailRow),
                                ],
                              })}
                            >
                              {ui.text($.resultLabel($.inputDetailRow))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-risk-control-view__panel-107">
                          {
                            <p className="views-admin-risk-control-view__description-23">
                              {ui.text($.t('admin.riskControl.table.highest'))}
                            </p>
                          }
                          {
                            <p className="views-admin-risk-control-view__description-24">
                              {ui.text($.inputDetailRow.highest_category || '-')}
                              {' / '}
                              {ui.text($.percent($.inputDetailRow.highest_score))}
                            </p>
                          }
                        </div>
                      }
                      {$.inputDetailRow.matched_keyword ? (
                        <div className="views-admin-risk-control-view__panel-108">
                          {
                            <p className="views-admin-risk-control-view__description-25">
                              {ui.text($.t('admin.riskControl.matchedKeyword'))}
                            </p>
                          }
                          {
                            <p
                              {...ui.dom({
                                className: 'views-admin-risk-control-view__description-26',
                                title: $.inputDetailRow.matched_keyword,
                              })}
                            >
                              {ui.text($.inputDetailRow.matched_keyword)}
                            </p>
                          }
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <div className="views-admin-risk-control-view__panel-109">
                      {
                        <div className="views-admin-risk-control-view__panel-110">
                          {
                            <div>
                              {
                                <p className="views-admin-risk-control-view__text-6">
                                  {ui.text($.t('admin.riskControl.inputDetailContent'))}
                                </p>
                              }
                              {
                                <p className="views-admin-risk-control-view__description-8">
                                  {ui.text($.inputDetailRow.endpoint || '-')}
                                  {' · '}
                                  {ui.text($.inputDetailRow.provider || '-')}
                                  {' / '}
                                  {ui.text($.inputDetailRow.model || '-')}
                                </p>
                              }
                            </div>
                          }
                          {$.inputDetailRow.group_name ? (
                            <span className="views-admin-risk-control-view__text-41">
                              {ui.text($.inputDetailRow.group_name)}
                            </span>
                          ) : null}
                        </div>
                      }
                      {<pre className="views-admin-risk-control-view__pre">{ui.text($.inputDetailText)}</pre>}
                    </div>
                  }
                </div>
              ) : null}
            </BaseDialog>
          }
        </div>
      }
    </AppLayout>
  )
})
