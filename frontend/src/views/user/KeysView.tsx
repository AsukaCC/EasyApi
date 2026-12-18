import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import DateTimePicker from '@/components/common/DateTimePicker'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useOnboardingStore } from '@/stores/onboarding'
import { useClipboard } from '@/composables/useClipboard'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { useTableSelection } from '@/composables/useTableSelection'
import { keysAPI, usageAPI, userGroupsAPI } from '@/api'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import BulkEditKeysModal from '@/components/keys/BulkEditKeysModal'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import EmptyState from '@/components/common/EmptyState'
import Select from '@/components/common/Select'
import SearchInput from '@/components/common/SearchInput'
import Icon from '@/components/icons/Icon'
import UseKeyModal from '@/components/keys/UseKeyModal'
import CodexExportOptions from '@/components/keys/CodexExportOptions'
import EndpointPopover from '@/components/keys/EndpointPopover'
import GroupOptionItem from '@/components/common/GroupOptionItem'
import GroupBadge from '@/components/common/GroupBadge'
import type {
  ApiKey,
  Group,
  PublicSettings,
  SubscriptionType,
  GroupPlatform,
  UpdateApiKeyRequest,
} from '@/types'
import type { Column } from '@/components/common/types'
import type { BatchApiKeyUsageStats } from '@/api/usage'
import { formatDateTime, formatPointAmount, formatPoints } from '@/utils/format'
import { maskApiKey } from '@/utils/maskApiKey'
import {
  buildCcSwitchImportDeeplink,
  OPENAI_CC_SWITCH_CODEX_MODEL,
  type CodexExportSettings,
} from '@/utils/ccswitchImport'
import './KeysView.css'

import * as ui from '@/ui/view'

export default ui.view('KeysView', [], [], [], (ctx) => {
  const { t } = useI18n()

  const formatPointRange = (used: number | null | undefined, limit: number | null | undefined): string =>
    `${formatPointAmount(used)} / ${formatPoints(limit)}`

  // Helper to format date for datetime-local input
  const formatDateTimeLocal = (isoDate: string): string => {
    return formatDateValue(isoDate, 'YYYY-MM-DDTHH:mm')
  }

  interface GroupOption {
    value: string
    label: string
    description: string | null
    rate: number
    userRate: number | null
    effectiveRate: number | null
    peakRateEnabled: boolean
    peakStart: string
    peakEnd: string
    peakRateMultiplier: number
    subscriptionType: SubscriptionType
    platform: GroupPlatform
  }

  const appStore = useAppStore()
  const onboardingStore = useOnboardingStore()
  const { copyToClipboard: clipboardCopy } = useClipboard()

  const allColumns = computed<Column[]>(() => [
    { key: 'name', label: t('common.name'), sortable: true },
    { key: 'id', label: t('keys.id'), sortable: true },
    { key: 'key', label: t('keys.apiKey'), sortable: false },
    { key: 'group', label: t('keys.group'), sortable: true },
    { key: 'current_concurrency', label: t('keys.currentConcurrency'), sortable: true },
    { key: 'usage', label: t('keys.usage'), sortable: false },
    { key: 'rate_limit', label: t('keys.rateLimitColumn'), sortable: false },
    { key: 'expires_at', label: t('keys.expiresAt'), sortable: true },
    { key: 'status', label: t('common.status'), sortable: true },
    { key: 'last_used_at', label: t('keys.lastUsedAt'), sortable: true },
    { key: 'last_used_ip', label: t('keys.lastUsedIP'), sortable: false },
    { key: 'created_at', label: t('keys.created'), sortable: true },
    { key: 'actions', label: t('common.actions'), sortable: false },
  ])

  const ALWAYS_VISIBLE_COLUMNS = new Set(['name', 'actions'])
  const DEFAULT_HIDDEN_COLUMNS = ['id', 'rate_limit', 'last_used_at', 'last_used_ip']
  const HIDDEN_COLUMNS_KEY = 'api-key-hidden-columns'
  const COLUMN_SETTINGS_VERSION_KEY = 'api-key-column-settings-version'
  const COLUMN_SETTINGS_VERSION = 3
  const VERSION_NEW_HIDDEN_COLUMNS: Record<number, string[]> = {
    2: ['last_used_ip'],
    3: ['id'],
  }

  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => !ALWAYS_VISIBLE_COLUMNS.has(col.key)),
  )

  const hiddenColumns = reactive<Set<string>>(new Set())

  const saveColumnsToStorage = () => {
    try {
      localStorage.setItem(HIDDEN_COLUMNS_KEY, JSON.stringify([...hiddenColumns]))
      localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
    } catch (error) {
      console.error('Failed to save API key table columns:', error)
    }
  }

  const loadSavedColumns = () => {
    hiddenColumns.clear()
    try {
      const saved = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      if (saved) {
        const parsed = JSON.parse(saved) as string[]
        const validColumnKeys = new Set(allColumns.value.map((col) => col.key))
        parsed
          .filter(
            (key) => typeof key === 'string' && validColumnKeys.has(key) && !ALWAYS_VISIBLE_COLUMNS.has(key),
          )
          .forEach((key) => hiddenColumns.add(key))
        const storedVersion = Number(localStorage.getItem(COLUMN_SETTINGS_VERSION_KEY) ?? '1')
        if (storedVersion < COLUMN_SETTINGS_VERSION) {
          for (let v = storedVersion + 1; v <= COLUMN_SETTINGS_VERSION; v++) {
            for (const key of VERSION_NEW_HIDDEN_COLUMNS[v] ?? []) {
              if (validColumnKeys.has(key) && !ALWAYS_VISIBLE_COLUMNS.has(key)) {
                hiddenColumns.add(key)
              }
            }
          }
          saveColumnsToStorage()
        } else {
          localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
        }
      } else {
        DEFAULT_HIDDEN_COLUMNS.forEach((key) => hiddenColumns.add(key))
        localStorage.setItem(COLUMN_SETTINGS_VERSION_KEY, String(COLUMN_SETTINGS_VERSION))
      }
    } catch (error) {
      console.error('Failed to load API key table columns:', error)
      DEFAULT_HIDDEN_COLUMNS.forEach((key) => hiddenColumns.add(key))
    }
  }

  const toggleColumn = (key: string) => {
    if (ALWAYS_VISIBLE_COLUMNS.has(key)) return
    if (hiddenColumns.has(key)) {
      hiddenColumns.delete(key)
    } else {
      hiddenColumns.add(key)
    }
    saveColumnsToStorage()
  }

  const isColumnVisible = (key: string) => !hiddenColumns.has(key)

  const columns = computed<Column[]>(() =>
    allColumns.value.filter((col) => ALWAYS_VISIBLE_COLUMNS.has(col.key) || !hiddenColumns.has(col.key)),
  )

  const apiKeys = ref<ApiKey[]>([])
  const showBulkEditModal = ref(false)
  const {
    selectedIds,
    selectedCount,
    setSelectedIds,
    clear: clearSelection,
    removeMany: removeSelectedIds,
  } = useTableSelection<ApiKey>({ rows: apiKeys, getId: (key) => key.id })
  const selectedApiKeys = computed(() => apiKeys.value.filter((key) => selectedIds.value.includes(key.id)))
  const selectionLabel = (key: ApiKey) => t('keys.bulkEdit.selectKey', { name: key.name })

  const handleSelectionChange = (ids: Array<string | number>) => {
    const visibleIds = new Set(apiKeys.value.map((key) => key.id))
    const selectedVisibleIds = ids.filter((id): id is string => typeof id === 'string' && visibleIds.has(id))
    setSelectedIds([...new Set(selectedVisibleIds)])
  }

  const handleBulkUpdated = (succeededIds: string[]) => {
    removeSelectedIds(succeededIds)
    void loadApiKeys()
  }

  const groups = ref<Group[]>([])
  const loading = ref(true)
  const submitting = ref(false)
  const now = ref(new Date())
  let resetTimer: ReturnType<typeof setInterval> | null = null
  const usageStats = ref<Record<string, BatchApiKeyUsageStats>>({})
  const userGroupRates = ref<Record<string, number>>({})

  const pagination = ref({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
    pages: 0,
  })
  const sortState = ref({
    sort_by: 'created_at',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  // Filter state
  const filterSearch = ref('')
  const filterStatus = ref('')
  const filterGroupId = ref('')

  const showCreateModal = ref(false)
  const showEditModal = ref(false)
  const showDeleteDialog = ref(false)
  const showResetQuotaDialog = ref(false)
  const showResetRateLimitDialog = ref(false)
  const showUseKeyModal = ref(false)
  const ccSwitchKey = ref<ApiKey | null>(null)
  const ccSwitchOptions = ref<CodexExportSettings>({
    model: OPENAI_CC_SWITCH_CODEX_MODEL,
    subagentModel: null,
    websocketEnabled: false,
  })
  const showColumnDropdown = ref(false)
  const selectedKey = ref<ApiKey | null>(null)
  const copiedKeyId = ref<string | null>(null)
  const publicSettings = ref<PublicSettings | null>(null)
  const columnDropdownRef = ref<HTMLElement | null>(null)
  let abortController: AbortController | null = null

  const keyGroupOptions = (key: ApiKey): Group[] => {
    const id = key.group_id || key.group_ids?.[0]
    if (!id) return []
    const group =
      groups.value.find((item) => item.id === id) || (key.group?.id === id ? key.group : undefined)
    return group ? [group] : []
  }

  const formData = ref({
    name: '',
    group_id: '' as string,
    status: 'active' as 'active' | 'inactive',
    use_custom_key: false,
    custom_key: '',
    enable_ip_restriction: false,
    ip_whitelist: '',
    ip_blacklist: '',
    // Quota settings (empty = unlimited)
    enable_quota: false,
    quota: null as number | null,
    // Rate limit settings
    enable_rate_limit: false,
    rate_limit_5h: null as number | null,
    rate_limit_1d: null as number | null,
    rate_limit_7d: null as number | null,
    enable_expiration: false,
    expiration_preset: '30' as '7' | '30' | '90' | 'custom',
    expiration_date: '',
  })

  // 自定义Key验证
  const customKeyError = computed(() => {
    if (!formData.value.use_custom_key || !formData.value.custom_key) {
      return ''
    }
    const key = formData.value.custom_key
    if (key.length < 16) {
      return t('keys.customKeyTooShort')
    }
    // 检查字符：只允许字母、数字、下划线、连字符
    if (!/^[a-zA-Z0-9_-]+$/.test(key)) {
      return t('keys.customKeyInvalidChars')
    }
    return ''
  })

  const statusOptions = computed(() => [
    { value: 'active', label: t('common.active') },
    { value: 'inactive', label: t('common.inactive') },
  ])

  const shouldSubmitEditStatus = (key: ApiKey, status: 'active' | 'inactive') => {
    if (key.status === 'quota_exhausted' || key.status === 'expired') {
      return status === 'active'
    }
    return true
  }

  // Filter dropdown options
  const groupFilterOptions = computed(() => [
    { value: '', label: t('keys.allGroups') },
    { value: 0, label: t('keys.noGroup') },
    ...groups.value.map((g) => ({ value: g.id, label: g.name })),
  ])

  const statusFilterOptions = computed(() => [
    { value: '', label: t('keys.allStatus') },
    { value: 'active', label: t('keys.status.active') },
    { value: 'inactive', label: t('keys.status.inactive') },
    { value: 'quota_exhausted', label: t('keys.status.quota_exhausted') },
    { value: 'expired', label: t('keys.status.expired') },
  ])

  const onFilterChange = () => {
    clearSelection()
    pagination.value.page = 1
    loadApiKeys()
  }

  const onGroupFilterChange = (value: string | number | boolean | null) => {
    filterGroupId.value = typeof value === 'string' ? value : ''
    onFilterChange()
  }

  const onStatusFilterChange = (value: string | number | boolean | null) => {
    filterStatus.value = value as string
    onFilterChange()
  }

  // Convert groups to Select options format with rate multiplier and subscription type
  const groupOptions = computed<GroupOption[]>(() =>
    groups.value.map((group) => ({
      value: group.id,
      label: group.name,
      description: group.description,
      rate: group.rate_multiplier,
      userRate: userGroupRates.value[group.id] ?? null,
      effectiveRate: group.effective_rate_multiplier ?? null,
      peakRateEnabled: group.peak_rate_enabled,
      peakStart: group.peak_start,
      peakEnd: group.peak_end,
      peakRateMultiplier: group.peak_rate_multiplier,
      subscriptionType: group.subscription_type,
      platform: group.platform,
    })),
  )

  const copyToClipboard = async (text: string, keyId: string) => {
    const success = await clipboardCopy(text, t('keys.copied'))
    if (success) {
      copiedKeyId.value = keyId
      setTimeout(() => {
        copiedKeyId.value = null
      }, 800)
    }
  }

  const isAbortError = (error: unknown) => {
    if (!error || typeof error !== 'object') return false
    const { name, code } = error as { name?: string; code?: string }
    return name === 'AbortError' || code === 'ERR_CANCELED'
  }

  const loadApiKeys = async () => {
    abortController?.abort()
    const controller = new AbortController()
    abortController = controller
    const { signal } = controller
    loading.value = true
    usageLoading.value = false
    try {
      // Build filters
      const filters: {
        search?: string
        status?: string
        group_id?: string | string
        sort_by?: string
        sort_order?: 'asc' | 'desc'
      } = {}
      if (filterSearch.value) filters.search = filterSearch.value
      if (filterStatus.value) filters.status = filterStatus.value
      if (filterGroupId.value !== '') filters.group_id = filterGroupId.value
      filters.sort_by = sortState.value.sort_by
      filters.sort_order = sortState.value.sort_order

      const response = await keysAPI.list(pagination.value.page, pagination.value.page_size, filters, {
        signal,
      })
      if (signal.aborted) return
      apiKeys.value = response.items.map((key) => ({
        ...key,
        group_ids: key.group_id ? [key.group_id] : key.group_ids?.[0] ? [key.group_ids[0]] : [],
      }))
      handleSelectionChange(selectedIds.value)
      pagination.value.total = response.total
      pagination.value.pages = response.pages

      // 用量统计要聚合 30 天的 usage_logs，可能比列表慢很多：不阻塞表格渲染，单独加载
      usageLoading.value = response.items.length > 0
      if (response.items.length > 0) {
        void loadUsageStats(
          response.items.map((k) => k.id),
          signal,
        )
      }
    } catch (error) {
      if (isAbortError(error)) {
        return
      }
      appStore.showError(t('keys.failedToLoad'))
    } finally {
      if (abortController === controller) {
        loading.value = false
      }
    }
  }

  const usageLoading = ref(false)

  const loadUsageStats = async (keyIds: string[], signal: AbortSignal) => {
    try {
      const usageResponse = await usageAPI.getDashboardApiKeysUsage(keyIds, { signal })
      if (signal.aborted) return
      usageStats.value = usageResponse.stats
    } catch (e) {
      if (!isAbortError(e)) {
        console.error('Failed to load usage stats:', e)
      }
    } finally {
      if (!signal.aborted) {
        usageLoading.value = false
      }
    }
  }

  const loadGroups = async () => {
    try {
      groups.value = await userGroupsAPI.getAvailable()
    } catch (error) {
      console.error('Failed to load groups:', error)
    }
  }

  const loadUserGroupRates = async () => {
    try {
      userGroupRates.value = await userGroupsAPI.getUserGroupRates()
    } catch (error) {
      console.error('Failed to load user group rates:', error)
    }
  }

  const loadPublicSettings = async () => {
    try {
      const settings = appStore.cachedPublicSettings ?? (await appStore.fetchPublicSettings())
      if (settings) {
        publicSettings.value = settings
      }
    } catch (error) {
      console.error('Failed to load public settings:', error)
    }
  }

  const openUseKeyModal = (key: ApiKey) => {
    selectedKey.value = key
    showUseKeyModal.value = true
  }

  const closeUseKeyModal = () => {
    showUseKeyModal.value = false
    selectedKey.value = null
  }

  const handlePageChange = (page: number) => {
    clearSelection()
    pagination.value.page = page
    loadApiKeys()
  }

  const handlePageSizeChange = (pageSize: number) => {
    clearSelection()
    pagination.value.page_size = pageSize
    pagination.value.page = 1
    loadApiKeys()
  }

  const handleSort = (key: string, order: 'asc' | 'desc') => {
    clearSelection()
    sortState.value.sort_by = key
    sortState.value.sort_order = order
    pagination.value.page = 1
    loadApiKeys()
  }

  const editKey = (key: ApiKey) => {
    selectedKey.value = key
    const hasIPRestriction = key.ip_whitelist?.length > 0 || key.ip_blacklist?.length > 0
    const hasExpiration = !!key.expires_at
    formData.value = {
      name: key.name,
      group_id: key.group_id || key.group_ids?.[0] || '',
      status: key.status === 'quota_exhausted' || key.status === 'expired' ? 'inactive' : key.status,
      use_custom_key: false,
      custom_key: '',
      enable_ip_restriction: hasIPRestriction,
      ip_whitelist: (key.ip_whitelist || []).join('\n'),
      ip_blacklist: (key.ip_blacklist || []).join('\n'),
      enable_quota: key.quota > 0,
      quota: key.quota > 0 ? key.quota : null,
      enable_rate_limit: key.rate_limit_5h > 0 || key.rate_limit_1d > 0 || key.rate_limit_7d > 0,
      rate_limit_5h: key.rate_limit_5h || null,
      rate_limit_1d: key.rate_limit_1d || null,
      rate_limit_7d: key.rate_limit_7d || null,
      enable_expiration: hasExpiration,
      expiration_preset: 'custom',
      expiration_date: key.expires_at ? formatDateTimeLocal(key.expires_at) : '',
    }
    showEditModal.value = true
  }

  const toggleKeyStatus = async (key: ApiKey) => {
    const newStatus = key.status === 'active' ? 'inactive' : 'active'
    try {
      await keysAPI.toggleStatus(key.id, newStatus)
      appStore.showSuccess(
        newStatus === 'active' ? t('keys.keyEnabledSuccess') : t('keys.keyDisabledSuccess'),
      )
      loadApiKeys()
    } catch (error) {
      appStore.showError(t('keys.failedToUpdateStatus'))
    }
  }

  const handleDocumentClick = (event: MouseEvent) => {
    const target = event.target as HTMLElement
    if (columnDropdownRef.value && !columnDropdownRef.value.contains(target)) {
      showColumnDropdown.value = false
    }
  }

  const confirmDelete = (key: ApiKey) => {
    selectedKey.value = key
    showDeleteDialog.value = true
  }

  const handleSubmit = async () => {
    // A key must be bound to at most one group; creation requires one.
    if (!formData.value.group_id) {
      appStore.showError(t('keys.groupRequired'))
      return
    }

    // Validate custom key if enabled
    if (!showEditModal.value && formData.value.use_custom_key) {
      if (!formData.value.custom_key) {
        appStore.showError(t('keys.customKeyRequired'))
        return
      }
      if (customKeyError.value) {
        appStore.showError(customKeyError.value)
        return
      }
    }

    // Parse IP lists only if IP restriction is enabled
    const parseIPList = (text: string): string[] =>
      text
        .split('\n')
        .map((ip) => ip.trim())
        .filter((ip) => ip.length > 0)
    const ipWhitelist = formData.value.enable_ip_restriction ? parseIPList(formData.value.ip_whitelist) : []
    const ipBlacklist = formData.value.enable_ip_restriction ? parseIPList(formData.value.ip_blacklist) : []

    // Calculate quota value (null/empty/0 = unlimited, stored as 0)
    const quota = formData.value.quota && formData.value.quota > 0 ? formData.value.quota : 0

    // Calculate expiration
    let expiresInDays: number | undefined
    let expiresAt: string | null | undefined
    if (formData.value.enable_expiration && formData.value.expiration_date) {
      if (!showEditModal.value) {
        // Create mode: calculate days from date
        const expDate = new Date(formData.value.expiration_date)
        const now = new Date()
        const diffDays = Math.ceil((expDate.getTime() - now.getTime()) / (1000 * 60 * 60 * 24))
        expiresInDays = diffDays > 0 ? diffDays : 1
      } else {
        // Edit mode: use custom date directly
        expiresAt = new Date(formData.value.expiration_date).toISOString()
      }
    } else if (showEditModal.value) {
      // Edit mode: if expiration disabled or date cleared, send empty string to clear
      expiresAt = ''
    }

    // Calculate rate limit values (send 0 when toggle is off)
    const rateLimitData = formData.value.enable_rate_limit
      ? {
          rate_limit_5h:
            formData.value.rate_limit_5h && formData.value.rate_limit_5h > 0
              ? formData.value.rate_limit_5h
              : 0,
          rate_limit_1d:
            formData.value.rate_limit_1d && formData.value.rate_limit_1d > 0
              ? formData.value.rate_limit_1d
              : 0,
          rate_limit_7d:
            formData.value.rate_limit_7d && formData.value.rate_limit_7d > 0
              ? formData.value.rate_limit_7d
              : 0,
        }
      : { rate_limit_5h: 0, rate_limit_1d: 0, rate_limit_7d: 0 }

    submitting.value = true
    try {
      if (showEditModal.value && selectedKey.value) {
        const updates: UpdateApiKeyRequest = {
          name: formData.value.name,
          group_id: formData.value.group_id,
          ip_whitelist: ipWhitelist,
          ip_blacklist: ipBlacklist,
          quota: quota,
          expires_at: expiresAt,
          rate_limit_5h: rateLimitData.rate_limit_5h,
          rate_limit_1d: rateLimitData.rate_limit_1d,
          rate_limit_7d: rateLimitData.rate_limit_7d,
        }
        if (shouldSubmitEditStatus(selectedKey.value, formData.value.status)) {
          updates.status = formData.value.status
        }
        await keysAPI.update(selectedKey.value.id, updates)
        appStore.showSuccess(t('keys.keyUpdatedSuccess'))
      } else {
        const customKey = formData.value.use_custom_key ? formData.value.custom_key : undefined
        await keysAPI.create(
          formData.value.name,
          formData.value.group_id,
          customKey,
          ipWhitelist,
          ipBlacklist,
          quota,
          expiresInDays,
          rateLimitData,
        )
        appStore.showSuccess(t('keys.keyCreatedSuccess'))
        // Only advance tour if active, on submit step, and creation succeeded
        if (onboardingStore.isCurrentStep('[data-tour="key-form-submit"]')) {
          onboardingStore.nextStep(500)
        }
      }
      closeModals()
      loadApiKeys()
    } catch (error: any) {
      const errorMsg = error.response?.data?.detail || t('keys.failedToSave')
      appStore.showError(errorMsg)
      // Don't advance tour on error
    } finally {
      submitting.value = false
    }
  }

  /**
   * 处理删除 API Key 的操作
   * 优化：错误处理改进，优先显示后端返回的具体错误消息（如权限不足等），
   * 若后端未返回消息则显示默认的国际化文本
   */
  const handleDelete = async () => {
    if (!selectedKey.value) return

    try {
      await keysAPI.delete(selectedKey.value.id)
      appStore.showSuccess(t('keys.keyDeletedSuccess'))
      showDeleteDialog.value = false
      loadApiKeys()
    } catch (error: any) {
      // 优先使用后端返回的错误消息，提供更具体的错误信息给用户
      const errorMsg = error?.message || t('keys.failedToDelete')
      appStore.showError(errorMsg)
    }
  }

  const closeModals = () => {
    showCreateModal.value = false
    showEditModal.value = false
    selectedKey.value = null
    formData.value = {
      name: '',
      group_id: '',
      status: 'active',
      use_custom_key: false,
      custom_key: '',
      enable_ip_restriction: false,
      ip_whitelist: '',
      ip_blacklist: '',
      enable_quota: false,
      quota: null,
      enable_rate_limit: false,
      rate_limit_5h: null,
      rate_limit_1d: null,
      rate_limit_7d: null,
      enable_expiration: false,
      expiration_preset: '30',
      expiration_date: '',
    }
  }

  // Show reset quota confirmation dialog
  const confirmResetQuota = () => {
    showResetQuotaDialog.value = true
  }

  // Set expiration date based on quick select days
  const setExpirationDays = (days: number) => {
    formData.value.expiration_preset = days.toString() as '7' | '30' | '90'
    const expDate = new Date()
    expDate.setDate(expDate.getDate() + days)
    formData.value.expiration_date = formatDateTimeLocal(expDate.toISOString())
  }

  // Reset quota used for an API key
  const resetQuotaUsed = async () => {
    const key = selectedKey.value
    if (!key) return
    showResetQuotaDialog.value = false
    try {
      const updatedKey = await keysAPI.update(key.id, { reset_quota: true })
      appStore.showSuccess(t('keys.quotaResetSuccess'))
      key.quota_used = updatedKey.quota_used
      if (key.status !== updatedKey.status) {
        key.status = updatedKey.status
        if (selectedKey.value?.id === key.id) {
          formData.value.status = updatedKey.status === 'active' ? 'active' : 'inactive'
        }
      }
    } catch (error: any) {
      const errorMsg = error.response?.data?.detail || t('keys.failedToResetQuota')
      appStore.showError(errorMsg)
    }
  }

  // Show reset rate limit confirmation dialog (from edit modal)
  const confirmResetRateLimit = () => {
    showResetRateLimitDialog.value = true
  }

  // Show reset rate limit confirmation dialog (from table row)
  const confirmResetRateLimitFromTable = (row: ApiKey) => {
    selectedKey.value = row
    showResetRateLimitDialog.value = true
  }

  // Reset rate limit usage for an API key
  const resetRateLimitUsage = async () => {
    if (!selectedKey.value) return
    showResetRateLimitDialog.value = false
    try {
      await keysAPI.update(selectedKey.value.id, { reset_rate_limit_usage: true })
      appStore.showSuccess(t('keys.rateLimitResetSuccess'))
      // Refresh key data
      await loadApiKeys()
      // Update the editing key with fresh data
      const refreshedKey = apiKeys.value.find((k) => k.id === selectedKey.value!.id)
      if (refreshedKey) {
        selectedKey.value = refreshedKey
      }
    } catch (error: any) {
      const errorMsg = error.response?.data?.detail || t('keys.failedToResetRateLimit')
      appStore.showError(errorMsg)
    }
  }

  const exportGroup = (row: ApiKey) => {
    const group = keyGroupOptions(row)[0]
    return group?.platform === 'openai' ? group : undefined
  }
  const selectedExportGroup = computed(() => selectedKey.value && exportGroup(selectedKey.value))

  const importToCcSwitch = (row: ApiKey) => {
    const group = exportGroup(row)
    if (!group) return
    ccSwitchOptions.value = {
      model: OPENAI_CC_SWITCH_CODEX_MODEL,
      subagentModel: null,
      websocketEnabled: group.ccs_codex_ws_enabled === true,
    }
    ccSwitchKey.value = row
  }

  const confirmCcSwitchImport = () => {
    const row = ccSwitchKey.value
    const options = ccSwitchOptions.value
    if (!row || !options.model.trim() || !exportGroup(row)) return
    ccSwitchKey.value = null
    const baseUrl = publicSettings.value?.api_base_url || window.location.origin
    const providerName = (publicSettings.value?.site_name || 'EasySub2api').trim() || 'EasySub2api'
    const deeplink = buildCcSwitchImportDeeplink({
      baseUrl,
      providerName,
      apiKey: row.key,
      codexWebsocketEnabled: options.websocketEnabled,
      codexModel: options.model,
      codexSubagentModel: options.subagentModel,
    })

    try {
      window.open(deeplink, '_self')

      // Check if the protocol handler worked by detecting if we're still focused
      setTimeout(() => {
        if (document.hasFocus()) {
          // Still focused means the protocol handler likely failed
          appStore.showError(t('keys.ccSwitchNotInstalled'))
        }
      }, 100)
    } catch (error) {
      appStore.showError(t('keys.ccSwitchNotInstalled'))
    }
  }

  function formatResetTime(resetAt: string | null): string {
    if (!resetAt) return ''
    const diff = new Date(resetAt).getTime() - now.value.getTime()
    if (diff <= 0) return t('keys.resetNow')
    const days = Math.floor(diff / 86400000)
    const hours = Math.floor((diff % 86400000) / 3600000)
    const mins = Math.floor((diff % 3600000) / 60000)
    if (days > 0) return `${days}d ${hours}h`
    if (hours > 0) return `${hours}h ${mins}m`
    return `${mins}m`
  }

  onMounted(() => {
    loadSavedColumns()
    loadApiKeys()
    loadGroups()
    loadUserGroupRates()
    loadPublicSettings()
    document.addEventListener('click', handleDocumentClick)
    resetTimer = setInterval(() => {
      now.value = new Date()
    }, 60000)
  })

  onUnmounted(() => {
    document.removeEventListener('click', handleDocumentClick)
    if (resetTimer) clearInterval(resetTimer)
  })

  const $ = ui.bindings({
    loadApiKeys,
    loading,
    t,
    showColumnDropdown,
    toggleableColumns,
    toggleColumn,
    isColumnVisible,
    showCreateModal,
    onFilterChange,
    filterSearch,
    filterGroupId,
    groupFilterOptions,
    onGroupFilterChange,
    filterStatus,
    statusFilterOptions,
    onStatusFilterChange,
    publicSettings,
    selectedCount,
    showBulkEditModal,
    clearSelection,
    columns,
    apiKeys,
    selectedIds,
    selectionLabel,
    handleSelectionChange,
    handleSort,
    maskApiKey,
    copyToClipboard,
    copiedKeyId,
    keyGroupOptions,
    userGroupRates,
    formatPoints,
    usageStats,
    formatPointRange,
    formatResetTime,
    confirmResetRateLimitFromTable,
    formatDateTime,
    openUseKeyModal,
    importToCcSwitch,
    exportGroup,
    toggleKeyStatus,
    editKey,
    confirmDelete,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    showEditModal,
    closeModals,
    submitting,
    handleSubmit,
    formData,
    groupOptions,
    customKeyError,
    statusOptions,
    formatPointAmount,
    selectedKey,
    confirmResetQuota,
    confirmResetRateLimit,
    setExpirationDays,
    selectedApiKeys,
    groups,
    handleBulkUpdated,
    showDeleteDialog,
    handleDelete,
    showResetQuotaDialog,
    resetQuotaUsed,
    showResetRateLimitDialog,
    resetRateLimitUsage,
    showUseKeyModal,
    selectedExportGroup,
    closeUseKeyModal,
    ccSwitchKey,
    ccSwitchOptions,
    confirmCcSwitchImport,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-9da60254b': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-9da60254b': '',
                    variant: 'outline',
                    onClick: $.loadApiKeys,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-9da60254b': '',
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-user-keys-view__icon-7' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <div
                  {...ui.dom({
                    'data-s-9da60254b': '',
                    className: 'keys-toolbar__columns',
                    ref: ctx.attach('columnDropdownRef', columnDropdownRef),
                  })}
                >
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-9da60254b': '',
                        variant: 'outline',
                        onClick: () => {
                          $.showColumnDropdown = !$.showColumnDropdown
                        },
                        className: 'btn btn-secondary',
                        title: $.t('keys.columnSettings'),
                      })}
                    >
                      {
                        <svg
                          {...ui.dom({
                            'data-s-9da60254b': '',
                            className: 'keys-toolbar__icon',
                            fill: 'none',
                            stroke: 'currentColor',
                            viewBox: '0 0 24 24',
                            strokeWidth: '1.5',
                          })}
                        >
                          {
                            <path
                              data-s-9da60254b=""
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              d="M9 4.5v15m6-15v15m-10.875 0h15.75c.621 0 1.125-.504 1.125-1.125V5.625c0-.621-.504-1.125-1.125-1.125H4.125C3.504 4.5 3 5.004 3 5.625v12.75c0 .621.504 1.125 1.125 1.125z"
                            />
                          }
                        </svg>
                      }
                      {<span data-s-9da60254b="">{ui.text($.t('keys.columnSettings'))}</span>}
                    </LiquidButton>
                  }
                  {$.showColumnDropdown ? (
                    <div data-s-9da60254b="" className="keys-toolbar__menu dropdown dropdown--menu">
                      {ui.list($.toggleableColumns, (col) => (
                        <LiquidButton
                          key={col.key}
                          {...ui.props({
                            'data-s-9da60254b': '',
                            variant: 'ghost',
                            onClick: () => {
                              $.toggleColumn(col.key)
                            },
                            className: 'dropdown-item',
                          })}
                        >
                          {<span data-s-9da60254b="">{ui.text(col.label)}</span>}
                          {$.isColumnVisible(col.key) ? (
                            <Icon
                              {...ui.props({
                                'data-s-9da60254b': '',
                                name: 'check',
                                size: 'sm',
                                className: 'views-user-keys-view__icon-2',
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
                    'data-s-9da60254b': '',
                    onClick: () => {
                      $.showCreateModal = true
                    },
                    className: 'btn btn-primary',
                    'data-tour': 'keys-create-btn',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-9da60254b': '',
                        name: 'plus',
                        size: 'md',
                        className: 'views-user-keys-view__icon-3',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('keys.createKey'))}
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
            'data-s-9da60254b': '',
            slots: {
              filters: () => (
                <div data-s-9da60254b="" className="keys-toolbar toolbar-surface">
                  {
                    <div data-s-9da60254b="" className="keys-toolbar__filters">
                      {
                        <SearchInput
                          {...ui.props({
                            'data-s-9da60254b': '',
                            placeholder: $.t('keys.searchPlaceholder'),
                            className: 'keys-toolbar__search',
                            onSearch: $.onFilterChange,
                            modelValue: $.filterSearch,
                            onUpdateModelValue: ($next: any) => {
                              $.filterSearch = $next
                            },
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-9da60254b': '',
                            modelValue: $.filterGroupId,
                            className: 'keys-toolbar__field',
                            options: $.groupFilterOptions,
                            onUpdateModelValue: $.onGroupFilterChange,
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-9da60254b': '',
                            modelValue: $.filterStatus,
                            className: 'keys-toolbar__field',
                            options: $.statusFilterOptions,
                            onUpdateModelValue: $.onStatusFilterChange,
                          })}
                        />
                      }
                      {$.publicSettings?.api_base_url ||
                      ($.publicSettings?.custom_endpoints?.length ?? 0) > 0 ? (
                        <EndpointPopover
                          {...ui.props({
                            'data-s-9da60254b': '',
                            apiBaseUrl: $.publicSettings?.api_base_url || '',
                            customEndpoints: $.publicSettings?.custom_endpoints || [],
                          })}
                        />
                      ) : null}
                    </div>
                  }
                  {$.selectedCount > 0 ? (
                    <div data-s-9da60254b="" className="keys-toolbar__selection">
                      {
                        <span data-s-9da60254b="">
                          {ui.text(
                            $.t('keys.bulkEdit.selectedCount', {
                              count: $.selectedCount,
                            }),
                          )}
                        </span>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-9da60254b': '',
                            size: 'sm',
                            className: 'btn btn-primary btn-sm',
                            disabled: $.loading,
                            'data-test': 'bulk-edit-keys',
                            onClick: () => {
                              $.showBulkEditModal = true
                            },
                          })}
                        >
                          {ui.text($.t('keys.bulkEdit.title'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-9da60254b': '',
                            variant: 'outline',
                            size: 'sm',
                            className: 'btn btn-secondary btn-sm',
                            onClick: $.clearSelection,
                          })}
                        >
                          {ui.text($.t('keys.bulkEdit.clearSelection'))}
                        </LiquidButton>
                      }
                    </div>
                  ) : null}
                </div>
              ),
              table: () => (
                <DataTable
                  {...ui.props({
                    'data-s-9da60254b': '',
                    columns: $.columns,
                    data: $.apiKeys,
                    loading: $.loading,
                    selectable: true,
                    rowKey: 'id',
                    selectedKeys: $.selectedIds,
                    selectionLabel: $.selectionLabel,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    onUpdateSelectedKeys: $.handleSelectionChange,
                    onSort: $.handleSort,
                    slots: {
                      'cell-id': ({ value }: any) => (
                        <span data-s-9da60254b="" className="views-user-keys-view__text-2">
                          {'#'}
                          {ui.text(value)}
                        </span>
                      ),
                      'cell-key': ({ value, row }: any) => (
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-6">
                          {
                            <code data-s-9da60254b="" className="views-user-keys-view__code code">
                              {ui.text($.maskApiKey(value))}
                            </code>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.copyToClipboard(value, row.id)
                                },
                                className: [
                                  'views-user-keys-view__action-3',
                                  $.copiedKeyId === row.id
                                    ? 'views-user-keys-view__action-12'
                                    : 'views-user-keys-view__action-13',
                                ],
                                title:
                                  $.copiedKeyId === row.id ? $.t('keys.copied') : $.t('keys.copyToClipboard'),
                              })}
                            >
                              {$.copiedKeyId === row.id ? (
                                <Icon
                                  {...ui.props({
                                    'data-s-9da60254b': '',
                                    name: 'check',
                                    size: 'sm',
                                    strokeWidth: 2,
                                  })}
                                />
                              ) : (
                                <Icon
                                  {...ui.props({ 'data-s-9da60254b': '', name: 'clipboard', size: 'sm' })}
                                />
                              )}
                            </LiquidButton>
                          }
                        </div>
                      ),
                      'cell-name': ({ value, row }: any) => (
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-7">
                          {
                            <span data-s-9da60254b="" className="views-user-keys-view__text-3">
                              {ui.text(value)}
                            </span>
                          }
                          {row.ip_whitelist?.length > 0 || row.ip_blacklist?.length > 0 ? (
                            <Icon
                              {...ui.props({
                                'data-s-9da60254b': '',
                                name: 'shield',
                                size: 'sm',
                                className: 'views-user-keys-view__icon-4',
                                title: $.t('keys.ipRestrictionEnabled'),
                              })}
                            />
                          ) : null}
                        </div>
                      ),
                      'cell-group': ({ row }: any) =>
                        $.keyGroupOptions(row).length > 0 ? (
                          <div
                            {...ui.dom({
                              'data-s-9da60254b': '',
                              className: 'key-groups',
                              title: $.keyGroupOptions(row)
                                .map((group) => group.name)
                                .join(', '),
                            })}
                          >
                            {ui.list($.keyGroupOptions(row), (group) => (
                              <GroupBadge
                                key={group.id}
                                {...ui.props({
                                  'data-s-9da60254b': '',
                                  name: group.name,
                                  platform: group.platform,
                                  subscriptionType: group.subscription_type,
                                  rateMultiplier: group.rate_multiplier,
                                  userRateMultiplier: $.userGroupRates[group.id] ?? null,
                                  effectiveRateMultiplier: group.effective_rate_multiplier ?? null,
                                  alwaysShowRate: true,
                                })}
                              />
                            ))}
                          </div>
                        ) : (
                          <span data-s-9da60254b="" className="views-user-keys-view__text-6">
                            {ui.text($.t('keys.noGroup'))}
                          </span>
                        ),
                      'cell-current_concurrency': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            'data-s-9da60254b': '',
                            className: [
                              'views-user-keys-view__text-11',
                              (value ?? 0) > 0
                                ? 'views-user-keys-view__text-12'
                                : 'views-user-keys-view__text-13',
                            ],
                          })}
                        >
                          {ui.text(value ?? 0)}
                        </span>
                      ),
                      'cell-usage': ({ row }: any) => (
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-8">
                          {
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-7">
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                  {ui.text($.t('keys.today'))}
                                  {':'}
                                </span>
                              }
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__text-3">
                                  {ui.text($.formatPoints($.usageStats[row.id]?.today_actual_cost ?? 0))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-9">
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                  {ui.text($.t('keys.total'))}
                                  {':'}
                                </span>
                              }
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__text-3">
                                  {ui.text($.formatPoints($.usageStats[row.id]?.total_actual_cost ?? 0))}
                                </span>
                              }
                            </div>
                          }
                          {row.quota > 0 ? (
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-10">
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-7">
                                  {
                                    <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                      {ui.text($.t('keys.quota'))}
                                      {':'}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-9da60254b': '',
                                        className: [
                                          'views-user-keys-view__text-14',
                                          row.quota_used >= row.quota
                                            ? 'views-user-keys-view__text-15'
                                            : row.quota_used >= row.quota * 0.8
                                              ? 'views-user-keys-view__text-16'
                                              : 'views-user-keys-view__text-17',
                                        ],
                                      })}
                                    >
                                      {ui.text($.formatPointRange(row.quota_used, row.quota))}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-11">
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-9da60254b': '',
                                        className: [
                                          'views-user-keys-view__panel-31',
                                          row.quota_used >= row.quota
                                            ? 'views-user-keys-view__panel-32'
                                            : row.quota_used >= row.quota * 0.8
                                              ? 'views-user-keys-view__panel-33'
                                              : 'views-user-keys-view__panel-34',
                                        ],
                                        style: {
                                          width: Math.min((row.quota_used / row.quota) * 100, 100) + '%',
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          ) : null}
                        </div>
                      ),
                      'cell-rate_limit': ({ row }: any) =>
                        row.rate_limit_5h > 0 || row.rate_limit_1d > 0 || row.rate_limit_7d > 0 ? (
                          <div data-s-9da60254b="" className="views-user-keys-view__panel-12">
                            {row.rate_limit_5h > 0 ? (
                              <div data-s-9da60254b="">
                                {
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-13">
                                    {
                                      <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                        {'5h'}
                                      </span>
                                    }
                                    {
                                      <span
                                        {...ui.dom({
                                          'data-s-9da60254b': '',
                                          className: [
                                            'views-user-keys-view__text-18',
                                            row.usage_5h >= row.rate_limit_5h
                                              ? 'views-user-keys-view__text-15'
                                              : row.usage_5h >= row.rate_limit_5h * 0.8
                                                ? 'views-user-keys-view__text-16'
                                                : 'views-user-keys-view__text-19',
                                          ],
                                        })}
                                      >
                                        {ui.text($.formatPointRange(row.usage_5h, row.rate_limit_5h))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-14">
                                    {
                                      <div
                                        {...ui.dom({
                                          'data-s-9da60254b': '',
                                          className: [
                                            'views-user-keys-view__panel-31',
                                            row.usage_5h >= row.rate_limit_5h
                                              ? 'views-user-keys-view__panel-32'
                                              : row.usage_5h >= row.rate_limit_5h * 0.8
                                                ? 'views-user-keys-view__panel-33'
                                                : 'views-user-keys-view__panel-35',
                                          ],
                                          style: {
                                            width:
                                              Math.min((row.usage_5h / row.rate_limit_5h) * 100, 100) + '%',
                                          },
                                        })}
                                      />
                                    }
                                  </div>
                                }
                                {row.reset_5h_at && $.formatResetTime(row.reset_5h_at) ? (
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-15">
                                    {' ⟳ '}
                                    {ui.text($.formatResetTime(row.reset_5h_at))}
                                  </div>
                                ) : null}
                              </div>
                            ) : null}
                            {row.rate_limit_1d > 0 ? (
                              <div data-s-9da60254b="">
                                {
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-13">
                                    {
                                      <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                        {'1d'}
                                      </span>
                                    }
                                    {
                                      <span
                                        {...ui.dom({
                                          'data-s-9da60254b': '',
                                          className: [
                                            'views-user-keys-view__text-18',
                                            row.usage_1d >= row.rate_limit_1d
                                              ? 'views-user-keys-view__text-15'
                                              : row.usage_1d >= row.rate_limit_1d * 0.8
                                                ? 'views-user-keys-view__text-16'
                                                : 'views-user-keys-view__text-19',
                                          ],
                                        })}
                                      >
                                        {ui.text($.formatPointRange(row.usage_1d, row.rate_limit_1d))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-14">
                                    {
                                      <div
                                        {...ui.dom({
                                          'data-s-9da60254b': '',
                                          className: [
                                            'views-user-keys-view__panel-31',
                                            row.usage_1d >= row.rate_limit_1d
                                              ? 'views-user-keys-view__panel-32'
                                              : row.usage_1d >= row.rate_limit_1d * 0.8
                                                ? 'views-user-keys-view__panel-33'
                                                : 'views-user-keys-view__panel-35',
                                          ],
                                          style: {
                                            width:
                                              Math.min((row.usage_1d / row.rate_limit_1d) * 100, 100) + '%',
                                          },
                                        })}
                                      />
                                    }
                                  </div>
                                }
                                {row.reset_1d_at && $.formatResetTime(row.reset_1d_at) ? (
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-15">
                                    {' ⟳ '}
                                    {ui.text($.formatResetTime(row.reset_1d_at))}
                                  </div>
                                ) : null}
                              </div>
                            ) : null}
                            {row.rate_limit_7d > 0 ? (
                              <div data-s-9da60254b="">
                                {
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-13">
                                    {
                                      <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                        {'7d'}
                                      </span>
                                    }
                                    {
                                      <span
                                        {...ui.dom({
                                          'data-s-9da60254b': '',
                                          className: [
                                            'views-user-keys-view__text-18',
                                            row.usage_7d >= row.rate_limit_7d
                                              ? 'views-user-keys-view__text-15'
                                              : row.usage_7d >= row.rate_limit_7d * 0.8
                                                ? 'views-user-keys-view__text-16'
                                                : 'views-user-keys-view__text-19',
                                          ],
                                        })}
                                      >
                                        {ui.text($.formatPointRange(row.usage_7d, row.rate_limit_7d))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-14">
                                    {
                                      <div
                                        {...ui.dom({
                                          'data-s-9da60254b': '',
                                          className: [
                                            'views-user-keys-view__panel-31',
                                            row.usage_7d >= row.rate_limit_7d
                                              ? 'views-user-keys-view__panel-32'
                                              : row.usage_7d >= row.rate_limit_7d * 0.8
                                                ? 'views-user-keys-view__panel-33'
                                                : 'views-user-keys-view__panel-35',
                                          ],
                                          style: {
                                            width:
                                              Math.min((row.usage_7d / row.rate_limit_7d) * 100, 100) + '%',
                                          },
                                        })}
                                      />
                                    }
                                  </div>
                                }
                                {row.reset_7d_at && $.formatResetTime(row.reset_7d_at) ? (
                                  <div data-s-9da60254b="" className="views-user-keys-view__panel-15">
                                    {' ⟳ '}
                                    {ui.text($.formatResetTime(row.reset_7d_at))}
                                  </div>
                                ) : null}
                              </div>
                            ) : null}
                            {row.usage_5h > 0 || row.usage_1d > 0 || row.usage_7d > 0 ? (
                              <button
                                {...ui.dom({
                                  'data-s-9da60254b': '',
                                  onClick: ui.event(['stop'], () => {
                                    $.confirmResetRateLimitFromTable(row)
                                  }),
                                  className: 'views-user-keys-view__action-4',
                                  title: $.t('keys.resetRateLimitUsage'),
                                })}
                              >
                                {
                                  <Icon
                                    {...ui.props({ 'data-s-9da60254b': '', name: 'refresh', size: 'xs' })}
                                  />
                                }{' '}
                                {ui.text($.t('keys.resetUsage'))}
                              </button>
                            ) : null}
                          </div>
                        ) : (
                          <span data-s-9da60254b="" className="views-user-keys-view__text-6">
                            {'-'}
                          </span>
                        ),
                      'cell-expires_at': ({ value }: any) =>
                        value ? (
                          <span
                            {...ui.dom({
                              'data-s-9da60254b': '',
                              className: [
                                'views-user-keys-view__panel-8',
                                new Date(value) < new Date()
                                  ? 'views-user-keys-view__text-20'
                                  : 'views-user-keys-view__text-21',
                              ],
                            })}
                          >
                            {ui.text($.formatDateTime(value))}
                          </span>
                        ) : (
                          <span data-s-9da60254b="" className="views-user-keys-view__text-6">
                            {ui.text($.t('keys.noExpiration'))}
                          </span>
                        ),
                      'cell-status': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            'data-s-9da60254b': '',
                            className: [
                              'badge',
                              value === 'active'
                                ? 'badge-success'
                                : value === 'quota_exhausted'
                                  ? 'badge-warning'
                                  : value === 'expired'
                                    ? 'badge-danger'
                                    : 'badge-gray',
                            ],
                          })}
                        >
                          {ui.text($.t('keys.status.' + value))}
                        </span>
                      ),
                      'cell-last_used_at': ({ value }: any) =>
                        value ? (
                          <span data-s-9da60254b="" className="views-user-keys-view__text-8">
                            {ui.text($.formatDateTime(value))}
                          </span>
                        ) : (
                          <span data-s-9da60254b="" className="views-user-keys-view__text-6">
                            {'-'}
                          </span>
                        ),
                      'cell-last_used_ip': ({ value }: any) =>
                        value ? (
                          <span data-s-9da60254b="" className="views-user-keys-view__text-8">
                            {ui.text(value)}
                          </span>
                        ) : (
                          <span data-s-9da60254b="" className="views-user-keys-view__text-6">
                            {'-'}
                          </span>
                        ),
                      'cell-created_at': ({ value }: any) => (
                        <span data-s-9da60254b="" className="views-user-keys-view__text-8">
                          {ui.text($.formatDateTime(value))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-16">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.openUseKeyModal(row)
                                },
                                className: 'views-user-keys-view__action-6',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-9da60254b': '', name: 'terminal', size: 'sm' })}
                                />
                              }
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__code">
                                  {ui.text($.t('keys.useKey'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {!$.publicSettings?.hide_ccs_import_button && $.exportGroup(row) ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.importToCcSwitch(row)
                                },
                                className: 'views-user-keys-view__action-7',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-9da60254b': '', name: 'upload', size: 'sm' })} />}
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__code">
                                  {ui.text($.t('keys.importToCcSwitch'))}
                                </span>
                              }
                            </LiquidButton>
                          ) : null}
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.toggleKeyStatus(row)
                                },
                                className: [
                                  'views-user-keys-view__action-14',
                                  row.status === 'active'
                                    ? 'views-user-keys-view__action-15'
                                    : 'views-user-keys-view__action-16',
                                ],
                              })}
                            >
                              {row.status === 'active' ? (
                                <Icon {...ui.props({ 'data-s-9da60254b': '', name: 'ban', size: 'sm' })} />
                              ) : (
                                <Icon
                                  {...ui.props({ 'data-s-9da60254b': '', name: 'checkCircle', size: 'sm' })}
                                />
                              )}
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__code">
                                  {ui.text(
                                    row.status === 'active' ? $.t('keys.disable') : $.t('keys.enable'),
                                  )}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.editKey(row)
                                },
                                className: 'views-user-keys-view__action-8',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-9da60254b': '', name: 'edit', size: 'sm' })} />}
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__code">
                                  {ui.text($.t('common.edit'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.confirmDelete(row)
                                },
                                className: 'views-user-keys-view__action-9',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-9da60254b': '', name: 'trash', size: 'sm' })} />}
                              {
                                <span data-s-9da60254b="" className="views-user-keys-view__code">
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
                            'data-s-9da60254b': '',
                            title: $.t('keys.noKeysYet'),
                            description: $.t('keys.createFirstKey'),
                            actionText: $.t('keys.createKey'),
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
                      'data-s-9da60254b': '',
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
            'data-s-9da60254b': '',
            show: $.showCreateModal || $.showEditModal,
            title: $.showEditModal ? $.t('keys.editKey') : $.t('keys.createKey'),
            width: 'normal',
            onClose: $.closeModals,
            slots: {
              footer: () => (
                <div data-s-9da60254b="" className="views-user-keys-view__panel-3">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-9da60254b': '',
                        variant: 'outline',
                        onClick: $.closeModals,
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
                        'data-s-9da60254b': '',
                        'aria-busy': $.submitting,
                        form: 'key-form',
                        type: 'submit',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                        'data-tour': 'key-form-submit',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-9da60254b': '',
                            loading: $.submitting,
                            loadingText: $.t('keys.saving'),
                          })}
                        >
                          {ui.text($.showEditModal ? $.t('common.update') : $.t('common.create'))}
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
                'data-s-9da60254b': '',
                id: 'key-form',
                onSubmit: ui.event(['prevent'], $.handleSubmit),
                className: 'views-user-keys-view__form',
              })}
            >
              {
                <div data-s-9da60254b="">
                  {
                    <label data-s-9da60254b="" className="input-label">
                      {ui.text($.t('keys.nameLabel'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-9da60254b': '',
                          type: 'text',
                          required: true,
                          className: 'input',
                          placeholder: $.t('keys.namePlaceholder'),
                          'data-tour': 'key-form-name',
                        },
                        ui.control(
                          'input',
                          'text',
                          $.formData.name,
                          ($next: any) => {
                            $.formData.name = $next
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
                <div data-s-9da60254b="">
                  {
                    <label data-s-9da60254b="" className="input-label">
                      {ui.text($.t('keys.groupLabel'))}
                    </label>
                  }
                  {
                    <div
                      data-s-9da60254b=""
                      className="views-user-keys-view__panel-17"
                      data-tour="key-form-group"
                    >
                      {
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-18">
                          {ui.text($.t('keys.selectGroup'))}
                        </div>
                      }
                      {
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-19">
                          {ui.list($.groupOptions, (option) => (
                            <label
                              key={String(option.value)}
                              data-s-9da60254b=""
                              className="views-user-keys-view__label"
                            >
                              {
                                <input
                                  {...ui.dom({
                                    'data-s-9da60254b': '',
                                    type: 'radio',
                                    name: 'api-key-group',
                                    checked: $.formData.group_id === String(option.value),
                                    className: 'views-user-keys-view__field-2',
                                    onNativeChange: () => {
                                      $.formData.group_id = String(option.value)
                                    },
                                  })}
                                />
                              }
                              {
                                <GroupOptionItem
                                  {...ui.props({
                                    'data-s-9da60254b': '',
                                    name: option.label,
                                    platform: option.platform,
                                    subscriptionType: option.subscriptionType,
                                    rateMultiplier: option.rate,
                                    userRateMultiplier: option.userRate,
                                    effectiveRateMultiplier: option.effectiveRate,
                                    peakRateEnabled: option.peakRateEnabled,
                                    peakStart: option.peakStart,
                                    peakEnd: option.peakEnd,
                                    peakRateMultiplier: option.peakRateMultiplier,
                                    description: option.description,
                                    selected: $.formData.group_id === String(option.value),
                                  })}
                                />
                              }
                            </label>
                          ))}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {!$.showEditModal ? (
                <div data-s-9da60254b="" className="views-user-keys-view__panel-20">
                  {
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-21">
                      {
                        <label data-s-9da60254b="" className="views-user-keys-view__label-2 input-label">
                          {ui.text($.t('keys.customKeyLabel'))}
                        </label>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-9da60254b': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.formData.use_custom_key = !$.formData.use_custom_key
                            },
                            className: [
                              'views-user-keys-view__action-17',
                              $.formData.use_custom_key
                                ? 'views-user-keys-view__action-18'
                                : 'views-user-keys-view__action-19',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-9da60254b': '',
                                className: [
                                  'views-user-keys-view__text-23',
                                  $.formData.use_custom_key
                                    ? 'toggle-thumb--on'
                                    : 'views-user-keys-view__text-24',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.formData.use_custom_key ? (
                    <div data-s-9da60254b="">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-9da60254b': '',
                              type: 'text',
                              className: [
                                'views-user-keys-view__field-3 input',
                                {
                                  'views-user-keys-view__field-6': $.customKeyError,
                                },
                              ],
                              placeholder: $.t('keys.customKeyPlaceholder'),
                            },
                            ui.control(
                              'input',
                              'text',
                              $.formData.custom_key,
                              ($next: any) => {
                                $.formData.custom_key = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {$.customKeyError ? (
                        <p data-s-9da60254b="" className="views-user-keys-view__description">
                          {ui.text($.customKeyError)}
                        </p>
                      ) : (
                        <p data-s-9da60254b="" className="input-hint">
                          {ui.text($.t('keys.customKeyHint'))}
                        </p>
                      )}
                    </div>
                  ) : null}
                </div>
              ) : null}
              {$.showEditModal ? (
                <div data-s-9da60254b="">
                  {
                    <label data-s-9da60254b="" className="input-label">
                      {ui.text($.t('keys.statusLabel'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-9da60254b': '',
                        options: $.statusOptions,
                        placeholder: $.t('keys.selectStatus'),
                        modelValue: $.formData.status,
                        onUpdateModelValue: ($next: any) => {
                          $.formData.status = $next
                        },
                      })}
                    />
                  }
                </div>
              ) : null}
              {
                <div data-s-9da60254b="" className="views-user-keys-view__panel-20">
                  {
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-21">
                      {
                        <label data-s-9da60254b="" className="views-user-keys-view__label-2 input-label">
                          {ui.text($.t('keys.ipRestriction'))}
                        </label>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-9da60254b': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.formData.enable_ip_restriction = !$.formData.enable_ip_restriction
                            },
                            className: [
                              'views-user-keys-view__action-17',
                              $.formData.enable_ip_restriction
                                ? 'views-user-keys-view__action-18'
                                : 'views-user-keys-view__action-19',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-9da60254b': '',
                                className: [
                                  'views-user-keys-view__text-23',
                                  $.formData.enable_ip_restriction
                                    ? 'toggle-thumb--on'
                                    : 'views-user-keys-view__text-24',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.formData.enable_ip_restriction ? (
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-22">
                      {
                        <div data-s-9da60254b="">
                          {
                            <label data-s-9da60254b="" className="input-label">
                              {ui.text($.t('keys.ipWhitelist'))}
                            </label>
                          }
                          {
                            <textarea
                              {...ui.dom(
                                {
                                  'data-s-9da60254b': '',
                                  rows: '3',
                                  className: 'views-user-keys-view__field-4 input',
                                  placeholder: $.t('keys.ipWhitelistPlaceholder'),
                                },
                                ui.control(
                                  'textarea',
                                  '',
                                  $.formData.ip_whitelist,
                                  ($next: any) => {
                                    $.formData.ip_whitelist = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p data-s-9da60254b="" className="input-hint">
                              {ui.text($.t('keys.ipWhitelistHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-9da60254b="">
                          {
                            <label data-s-9da60254b="" className="input-label">
                              {ui.text($.t('keys.ipBlacklist'))}
                            </label>
                          }
                          {
                            <textarea
                              {...ui.dom(
                                {
                                  'data-s-9da60254b': '',
                                  rows: '3',
                                  className: 'views-user-keys-view__field-4 input',
                                  placeholder: $.t('keys.ipBlacklistPlaceholder'),
                                },
                                ui.control(
                                  'textarea',
                                  '',
                                  $.formData.ip_blacklist,
                                  ($next: any) => {
                                    $.formData.ip_blacklist = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p data-s-9da60254b="" className="input-hint">
                              {ui.text($.t('keys.ipBlacklistHint'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
              {
                <div data-s-9da60254b="" className="views-user-keys-view__panel-20">
                  {
                    <label data-s-9da60254b="" className="input-label">
                      {ui.text($.t('keys.quotaLimit'))}
                    </label>
                  }
                  {
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-23">
                      {
                        <div data-s-9da60254b="">
                          {
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-4">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-9da60254b': '',
                                    name: 'points',
                                    size: 'sm',
                                    className: 'views-user-keys-view__text-9',
                                  })}
                                />
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-s-9da60254b': '',
                                      type: 'number',
                                      step: '0.01',
                                      min: '0',
                                      className: 'views-user-keys-view__field-5 input',
                                      placeholder: $.t('keys.quotaAmountPlaceholder'),
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.formData.quota,
                                      ($next: any) => {
                                        $.formData.quota = $next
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
                            <p data-s-9da60254b="" className="input-hint">
                              {ui.text($.t('keys.quotaAmountHint'))}
                            </p>
                          }
                        </div>
                      }
                      {$.showEditModal && $.selectedKey && $.selectedKey.quota > 0 ? (
                        <div data-s-9da60254b="">
                          {
                            <label data-s-9da60254b="" className="input-label">
                              {ui.text($.t('keys.quotaUsed'))}
                            </label>
                          }
                          {
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-6">
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-24">
                                  {
                                    <span data-s-9da60254b="" className="views-user-keys-view__text-3">
                                      {ui.text($.formatPointAmount($.selectedKey.quota_used))}
                                    </span>
                                  }
                                  {
                                    <span data-s-9da60254b="" className="views-user-keys-view__text-10">
                                      {'/'}
                                    </span>
                                  }
                                  {
                                    <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                      {ui.text($.formatPoints($.selectedKey.quota))}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-9da60254b': '',
                                    variant: 'outline',
                                    type: 'button',
                                    onClick: $.confirmResetQuota,
                                    className: 'views-user-keys-view__panel-8 btn btn-secondary',
                                    title: $.t('keys.resetQuotaUsed'),
                                  })}
                                >
                                  {ui.text($.t('keys.reset'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      ) : null}
                    </div>
                  }
                </div>
              }
              {
                <div data-s-9da60254b="" className="views-user-keys-view__panel-20">
                  {
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-21">
                      {
                        <label data-s-9da60254b="" className="views-user-keys-view__label-2 input-label">
                          {ui.text($.t('keys.rateLimitSection'))}
                        </label>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-9da60254b': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.formData.enable_rate_limit = !$.formData.enable_rate_limit
                            },
                            className: [
                              'views-user-keys-view__action-17',
                              $.formData.enable_rate_limit
                                ? 'views-user-keys-view__action-18'
                                : 'views-user-keys-view__action-19',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-9da60254b': '',
                                className: [
                                  'views-user-keys-view__text-23',
                                  $.formData.enable_rate_limit
                                    ? 'toggle-thumb--on'
                                    : 'views-user-keys-view__text-24',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.formData.enable_rate_limit ? (
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-22">
                      {
                        <p data-s-9da60254b="" className="views-user-keys-view__description-2 input-hint">
                          {ui.text($.t('keys.rateLimitHint'))}
                        </p>
                      }
                      {
                        <div data-s-9da60254b="">
                          {
                            <label data-s-9da60254b="" className="input-label">
                              {ui.text($.t('keys.rateLimit5h'))}
                            </label>
                          }
                          {
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-4">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-9da60254b': '',
                                    name: 'points',
                                    size: 'sm',
                                    className: 'views-user-keys-view__text-9',
                                  })}
                                />
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-s-9da60254b': '',
                                      type: 'number',
                                      step: '0.01',
                                      min: '0',
                                      className: 'views-user-keys-view__field-5 input',
                                      placeholder: '0',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.formData.rate_limit_5h,
                                      ($next: any) => {
                                        $.formData.rate_limit_5h = $next
                                      },
                                      ['number'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {$.showEditModal && $.selectedKey && $.selectedKey.rate_limit_5h > 0 ? (
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-25">
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-6">
                                  {
                                    <div data-s-9da60254b="" className="views-user-keys-view__panel-26">
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-9da60254b': '',
                                            className: [
                                              'views-user-keys-view__text-14',
                                              $.selectedKey.usage_5h >= $.selectedKey.rate_limit_5h
                                                ? 'views-user-keys-view__text-15'
                                                : $.selectedKey.usage_5h >= $.selectedKey.rate_limit_5h * 0.8
                                                  ? 'views-user-keys-view__text-16'
                                                  : 'views-user-keys-view__text-17',
                                            ],
                                          })}
                                        >
                                          {ui.text($.formatPointAmount($.selectedKey.usage_5h))}
                                        </span>
                                      }
                                      {
                                        <span data-s-9da60254b="" className="views-user-keys-view__text-10">
                                          {'/'}
                                        </span>
                                      }
                                      {
                                        <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                          {ui.text($.formatPoints($.selectedKey.rate_limit_5h))}
                                        </span>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-11">
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-9da60254b': '',
                                        className: [
                                          'views-user-keys-view__panel-31',
                                          $.selectedKey.usage_5h >= $.selectedKey.rate_limit_5h
                                            ? 'views-user-keys-view__panel-32'
                                            : $.selectedKey.usage_5h >= $.selectedKey.rate_limit_5h * 0.8
                                              ? 'views-user-keys-view__panel-33'
                                              : 'views-user-keys-view__panel-36',
                                        ],
                                        style: {
                                          width:
                                            Math.min(
                                              ($.selectedKey.usage_5h / $.selectedKey.rate_limit_5h) * 100,
                                              100,
                                            ) + '%',
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <div data-s-9da60254b="">
                          {
                            <label data-s-9da60254b="" className="input-label">
                              {ui.text($.t('keys.rateLimit1d'))}
                            </label>
                          }
                          {
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-4">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-9da60254b': '',
                                    name: 'points',
                                    size: 'sm',
                                    className: 'views-user-keys-view__text-9',
                                  })}
                                />
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-s-9da60254b': '',
                                      type: 'number',
                                      step: '0.01',
                                      min: '0',
                                      className: 'views-user-keys-view__field-5 input',
                                      placeholder: '0',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.formData.rate_limit_1d,
                                      ($next: any) => {
                                        $.formData.rate_limit_1d = $next
                                      },
                                      ['number'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {$.showEditModal && $.selectedKey && $.selectedKey.rate_limit_1d > 0 ? (
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-25">
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-6">
                                  {
                                    <div data-s-9da60254b="" className="views-user-keys-view__panel-26">
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-9da60254b': '',
                                            className: [
                                              'views-user-keys-view__text-14',
                                              $.selectedKey.usage_1d >= $.selectedKey.rate_limit_1d
                                                ? 'views-user-keys-view__text-15'
                                                : $.selectedKey.usage_1d >= $.selectedKey.rate_limit_1d * 0.8
                                                  ? 'views-user-keys-view__text-16'
                                                  : 'views-user-keys-view__text-17',
                                            ],
                                          })}
                                        >
                                          {ui.text($.formatPointAmount($.selectedKey.usage_1d))}
                                        </span>
                                      }
                                      {
                                        <span data-s-9da60254b="" className="views-user-keys-view__text-10">
                                          {'/'}
                                        </span>
                                      }
                                      {
                                        <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                          {ui.text($.formatPoints($.selectedKey.rate_limit_1d))}
                                        </span>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-11">
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-9da60254b': '',
                                        className: [
                                          'views-user-keys-view__panel-31',
                                          $.selectedKey.usage_1d >= $.selectedKey.rate_limit_1d
                                            ? 'views-user-keys-view__panel-32'
                                            : $.selectedKey.usage_1d >= $.selectedKey.rate_limit_1d * 0.8
                                              ? 'views-user-keys-view__panel-33'
                                              : 'views-user-keys-view__panel-36',
                                        ],
                                        style: {
                                          width:
                                            Math.min(
                                              ($.selectedKey.usage_1d / $.selectedKey.rate_limit_1d) * 100,
                                              100,
                                            ) + '%',
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <div data-s-9da60254b="">
                          {
                            <label data-s-9da60254b="" className="input-label">
                              {ui.text($.t('keys.rateLimit7d'))}
                            </label>
                          }
                          {
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-4">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-9da60254b': '',
                                    name: 'points',
                                    size: 'sm',
                                    className: 'views-user-keys-view__text-9',
                                  })}
                                />
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-s-9da60254b': '',
                                      type: 'number',
                                      step: '0.01',
                                      min: '0',
                                      className: 'views-user-keys-view__field-5 input',
                                      placeholder: '0',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.formData.rate_limit_7d,
                                      ($next: any) => {
                                        $.formData.rate_limit_7d = $next
                                      },
                                      ['number'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                          {$.showEditModal && $.selectedKey && $.selectedKey.rate_limit_7d > 0 ? (
                            <div data-s-9da60254b="" className="views-user-keys-view__panel-25">
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-6">
                                  {
                                    <div data-s-9da60254b="" className="views-user-keys-view__panel-26">
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-9da60254b': '',
                                            className: [
                                              'views-user-keys-view__text-14',
                                              $.selectedKey.usage_7d >= $.selectedKey.rate_limit_7d
                                                ? 'views-user-keys-view__text-15'
                                                : $.selectedKey.usage_7d >= $.selectedKey.rate_limit_7d * 0.8
                                                  ? 'views-user-keys-view__text-16'
                                                  : 'views-user-keys-view__text-17',
                                            ],
                                          })}
                                        >
                                          {ui.text($.formatPointAmount($.selectedKey.usage_7d))}
                                        </span>
                                      }
                                      {
                                        <span data-s-9da60254b="" className="views-user-keys-view__text-10">
                                          {'/'}
                                        </span>
                                      }
                                      {
                                        <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                                          {ui.text($.formatPoints($.selectedKey.rate_limit_7d))}
                                        </span>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-9da60254b="" className="views-user-keys-view__panel-11">
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-9da60254b': '',
                                        className: [
                                          'views-user-keys-view__panel-31',
                                          $.selectedKey.usage_7d >= $.selectedKey.rate_limit_7d
                                            ? 'views-user-keys-view__panel-32'
                                            : $.selectedKey.usage_7d >= $.selectedKey.rate_limit_7d * 0.8
                                              ? 'views-user-keys-view__panel-33'
                                              : 'views-user-keys-view__panel-36',
                                        ],
                                        style: {
                                          width:
                                            Math.min(
                                              ($.selectedKey.usage_7d / $.selectedKey.rate_limit_7d) * 100,
                                              100,
                                            ) + '%',
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                      {$.showEditModal &&
                      $.selectedKey &&
                      ($.selectedKey.rate_limit_5h > 0 ||
                        $.selectedKey.rate_limit_1d > 0 ||
                        $.selectedKey.rate_limit_7d > 0) ? (
                        <div data-s-9da60254b="">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'outline',
                                type: 'button',
                                onClick: $.confirmResetRateLimit,
                                className: 'views-user-keys-view__panel-8 btn btn-secondary',
                              })}
                            >
                              {ui.text($.t('keys.resetRateLimitUsage'))}
                            </LiquidButton>
                          }
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              }
              {
                <div data-s-9da60254b="" className="views-user-keys-view__panel-20">
                  {
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-21">
                      {
                        <label data-s-9da60254b="" className="views-user-keys-view__label-2 input-label">
                          {ui.text($.t('keys.expiration'))}
                        </label>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-9da60254b': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.formData.enable_expiration = !$.formData.enable_expiration
                            },
                            className: [
                              'views-user-keys-view__action-17',
                              $.formData.enable_expiration
                                ? 'views-user-keys-view__action-18'
                                : 'views-user-keys-view__action-19',
                            ],
                          })}
                        >
                          {
                            <span
                              {...ui.dom({
                                'data-s-9da60254b': '',
                                className: [
                                  'views-user-keys-view__text-23',
                                  $.formData.enable_expiration
                                    ? 'toggle-thumb--on'
                                    : 'views-user-keys-view__text-24',
                                ],
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.formData.enable_expiration ? (
                    <div data-s-9da60254b="" className="views-user-keys-view__panel-22">
                      {
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-27">
                          {ui.list(['7', '30', '90'], (days) => (
                            <LiquidButton
                              key={days}
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.setExpirationDays(parseInt(days))
                                },
                                className: [
                                  'views-user-keys-view__action-20',
                                  $.formData.expiration_preset === days
                                    ? 'views-user-keys-view__action-21'
                                    : 'views-user-keys-view__action-22',
                                ],
                              })}
                            >
                              {ui.text(
                                $.showEditModal
                                  ? $.t('keys.extendDays', {
                                      days,
                                    })
                                  : $.t('keys.expiresInDays', {
                                      days,
                                    }),
                              )}
                            </LiquidButton>
                          ))}
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-9da60254b': '',
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.formData.expiration_preset = 'custom'
                                },
                                className: [
                                  'views-user-keys-view__action-20',
                                  $.formData.expiration_preset === 'custom'
                                    ? 'views-user-keys-view__action-21'
                                    : 'views-user-keys-view__action-22',
                                ],
                              })}
                            >
                              {ui.text($.t('keys.customDate'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                      {
                        <div data-s-9da60254b="">
                          {
                            <label data-s-9da60254b="" className="input-label">
                              {ui.text($.t('keys.expirationDate'))}
                            </label>
                          }
                          {
                            <DateTimePicker
                              {...ui.props({
                                'data-s-9da60254b': '',
                                type: 'datetime-local',
                                className: 'input',
                                modelValue: $.formData.expiration_date,
                                onUpdateModelValue: ($next: any) => {
                                  $.formData.expiration_date = $next
                                },
                              })}
                            />
                          }
                          {
                            <p data-s-9da60254b="" className="input-hint">
                              {ui.text($.t('keys.expirationDateHint'))}
                            </p>
                          }
                        </div>
                      }
                      {$.showEditModal && $.selectedKey?.expires_at ? (
                        <div data-s-9da60254b="" className="views-user-keys-view__panel-8">
                          {
                            <span data-s-9da60254b="" className="views-user-keys-view__text-7">
                              {ui.text($.t('keys.currentExpiration'))}
                              {': '}
                            </span>
                          }
                          {
                            <span data-s-9da60254b="" className="views-user-keys-view__text-3">
                              {ui.text($.formatDateTime($.selectedKey.expires_at))}
                            </span>
                          }
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              }
            </form>
          }
        </BaseDialog>
      }
      {
        <BulkEditKeysModal
          {...ui.props({
            'data-s-9da60254b': '',
            show: $.showBulkEditModal,
            selectedKeys: $.selectedApiKeys,
            groups: $.groups,
            onClose: () => {
              $.showBulkEditModal = false
            },
            onUpdated: $.handleBulkUpdated,
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-9da60254b': '',
            show: $.showDeleteDialog,
            title: $.t('keys.deleteKey'),
            message: $.t('keys.deleteConfirmMessage', {
              name: $.selectedKey?.name,
            }),
            confirmText: $.t('common.delete'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.handleDelete,
            onCancel: () => {
              $.showDeleteDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-9da60254b': '',
            show: $.showResetQuotaDialog,
            title: $.t('keys.resetQuotaTitle'),
            message: $.t('keys.resetQuotaConfirmMessage', {
              name: $.selectedKey?.name,
              used: $.formatPoints($.selectedKey?.quota_used),
            }),
            confirmText: $.t('keys.reset'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.resetQuotaUsed,
            onCancel: () => {
              $.showResetQuotaDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-9da60254b': '',
            show: $.showResetRateLimitDialog,
            title: $.t('keys.resetRateLimitTitle'),
            message: $.t('keys.resetRateLimitConfirmMessage', {
              name: $.selectedKey?.name,
            }),
            confirmText: $.t('keys.reset'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.resetRateLimitUsage,
            onCancel: () => {
              $.showResetRateLimitDialog = false
            },
          })}
        />
      }
      {
        <UseKeyModal
          {...ui.props({
            'data-s-9da60254b': '',
            show: $.showUseKeyModal,
            apiKey: $.selectedKey?.key || '',
            baseUrl: $.publicSettings?.api_base_url || '',
            platform: $.selectedExportGroup?.platform || null,
            allowMessagesDispatch: $.selectedExportGroup?.allow_messages_dispatch || false,
            codexWebsocketEnabled: $.selectedExportGroup?.ccs_codex_ws_enabled === true,
            onClose: $.closeUseKeyModal,
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-9da60254b': '',
            show: !!$.ccSwitchKey,
            title: $.t('keys.useKeyModal.codexOptions.exportTitle'),
            onClose: () => {
              $.ccSwitchKey = null
            },
            slots: {
              footer: () => (
                <>
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-9da60254b': '',
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        onClick: () => {
                          $.ccSwitchKey = null
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-9da60254b': '',
                        type: 'button',
                        className: 'btn btn-primary',
                        disabled: !$.ccSwitchOptions.model.trim(),
                        onClick: $.confirmCcSwitchImport,
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-9da60254b': '', name: 'upload', size: 'sm' })} />}
                      {ui.text($.t('keys.useKeyModal.codexOptions.export'))}
                    </LiquidButton>
                  }
                </>
              ),
            },
          })}
        >
          {
            <CodexExportOptions
              {...ui.props({
                'data-s-9da60254b': '',
                modelValue: $.ccSwitchOptions,
                onUpdateModelValue: ($next: any) => {
                  $.ccSwitchOptions = $next
                },
              })}
            />
          }
        </BaseDialog>
      }
    </AppLayout>
  )
})
