import { readListPage } from '@/composables/usePageRequest'
import ColumnPicker from '@/components/common/ColumnPicker'
import { useRoute, useRouter } from '@/router/navigation'
import { LiquidButton, LiquidBadge } from '@/components/liquid'
import {
  DropdownMenuItem, DropdownMenuSeparator,
} from '@asukacc/liquid-sc/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import RowActionMenu from '@/components/common/RowActionMenu'
import { formatDateValue } from '@/utils/datetime'
import KeyEditorDialog, { newKeyDraft } from '@/components/keys/KeyEditorDialog'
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
import GroupBadge from '@/components/common/GroupBadge'
import type {
  ApiKey,
  Group,
  PublicSettings,
  UpdateApiKeyRequest,
} from '@/types'
import type { Column } from '@/components/common/types'
import type { BatchApiKeyUsageStats } from '@/api/usage'
import { formatPointAmount, formatPoints } from '@/utils/format'
import { maskApiKey } from '@/utils/maskApiKey'
import {
  buildCcSwitchImportDeeplink,
  OPENAI_CC_SWITCH_CODEX_MODEL,
  type CodexExportSettings,
} from '@/utils/ccswitchImport'
import './KeysView.css'

import * as ui from '@/ui/view'

export default ui.view('KeysView', [], [], [], (_ctx) => {
  const { t } = useI18n()

  const formatPointRange = (used: number | null | undefined, limit: number | null | undefined): string =>
    `${formatPointAmount(used)} / ${formatPoints(limit)}`

  // Helper to format date for datetime-local input
  const formatDateTimeLocal = (isoDate: string): string => {
    return formatDateValue(isoDate, 'YYYY-MM-DDTHH:mm')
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

  const formData = ref(newKeyDraft())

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

      const response = await readListPage(pagination.value.page,
        next => keysAPI.list(next, pagination.value.page_size, filters, { signal }),
        () => !signal.aborted,
      )
      if (signal.aborted) return
      pagination.value.page = response.page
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
    formData.value = newKeyDraft()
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

  const route = useRoute()
  const router = useRouter()
  onMounted(() => {
    if (route.query.create === '1') {
      showCreateModal.value = true
      const query = { ...route.query }
      delete query.create
      void router.replace({ path: route.path, query, hash: route.hash })
    }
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

  const renderDate = (value: string, expired = false) => (
    <time dateTime={value} className={'inline-flex flex-col text-xs tabular-nums ' + (expired ? 'text-destructive' : '')}>
      <span>{formatDateValue(value, 'YYYY-MM-DD')}</span>
      <span className={expired ? '' : 'text-muted-foreground'}>{formatDateValue(value, 'HH:mm:ss')}</span>
    </time>
  )

  const renderLimit = (label: string, used: number, limit: number) => {
    const percent = Math.min(100, Math.max(0, used / limit * 100))
    const color = percent >= 100 ? 'bg-destructive' : percent >= 80 ? 'bg-amber-500' : 'bg-primary'
    return (
      <div className="space-y-1">
        <div className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
          <span className="shrink-0 whitespace-nowrap text-muted-foreground">{label}</span>
          <span className={'ml-auto min-w-0 text-right [word-break:keep-all] ' + (percent >= 100 ? 'font-medium text-destructive' : '')}>
            {formatPointRange(used, limit)}
          </span>
        </div>
        <div className="h-1 overflow-hidden rounded-full bg-muted" aria-hidden="true">
          <div className={'h-full rounded-full ' + color} style={{ width: percent + '%' }} />
        </div>
      </div>
    )
  }

  const renderActions = (key: ApiKey) => (
    <div className="flex items-center justify-start gap-0.5">
      <Tooltip>
        <TooltipTrigger render={<LiquidButton size="icon-sm" variant="ghost" type="button"
          aria-label={t('keys.useKey') + ' ' + key.name} onClick={() => openUseKeyModal(key)} />}>
          <Icon name="terminal" size="sm" />
        </TooltipTrigger>
        <TooltipContent glass={false}>{t('keys.useKey')}</TooltipContent>
      </Tooltip>
      <Tooltip>
        <TooltipTrigger render={<LiquidButton size="icon-sm" variant="ghost" type="button"
          aria-label={t('common.edit') + ' ' + key.name} onClick={() => editKey(key)} />}>
          <Icon name="edit" size="sm" />
        </TooltipTrigger>
        <TooltipContent glass={false}>{t('common.edit')}</TooltipContent>
      </Tooltip>
      <RowActionMenu label={t('common.more') + ' ' + key.name}>
        {!publicSettings.value?.hide_ccs_import_button && exportGroup(key) && (
          <DropdownMenuItem onClick={() => importToCcSwitch(key)}>
            <Icon name="upload" size="sm" />{t('keys.importToCcSwitch')}
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onClick={() => void toggleKeyStatus(key)}>
          <Icon name={key.status === 'active' ? 'ban' : 'checkCircle'} size="sm" />
          {t(key.status === 'active' ? 'keys.disable' : 'keys.enable')}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem variant="destructive" onClick={() => confirmDelete(key)}>
          <Icon name="trash" size="sm" />{t('common.delete')}
        </DropdownMenuItem>
      </RowActionMenu>
    </div>
  )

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
    copyToClipboard,
    copiedKeyId,
    userGroupRates,
    formatPoints,
    usageStats,
    formatResetTime,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    selectedKey,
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
    <AppLayout data-s-9da60254b="">
      {
        <TablePageLayout
          {...ui.props({
            'data-s-9da60254b': '',
            slots: {
              actions: () => (
                <>
                  <LiquidButton type="button" variant="outline" size="icon-sm" onClick={$.loadApiKeys}
                    disabled={$.loading} aria-label={t('common.refresh')} title={t('common.refresh')}>
                    <Icon name="refresh" size="sm" className={$.loading ? 'animate-spin' : ''} />
                  </LiquidButton>
                  <ColumnPicker columns={$.toggleableColumns} isVisible={$.isColumnVisible} onToggle={$.toggleColumn} />
                  <LiquidButton type="button" size="sm" onClick={() => { $.showCreateModal = true }} data-tour="keys-create-btn">
                    <Icon name="plus" size="sm" />{t('keys.createKey')}
                  </LiquidButton>
                </>
              ),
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
                            className: '',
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
                            className: '',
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
                      'cell-id': ({ value }: { value: string }) => (
                        <span className="block max-w-32 truncate font-mono text-xs text-muted-foreground" title={value}>{value}</span>
                      ),
                      'cell-key': ({ row }: { row: ApiKey }) => {
                        const copied = $.copiedKeyId === row.id
                        const label = t(copied ? 'keys.copied' : 'keys.copyToClipboard')
                        return (
                          <div className="flex items-center gap-1">
                            <code className="font-mono text-xs">{maskApiKey(row.key)}</code>
                            <Tooltip>
                              <TooltipTrigger render={<LiquidButton type="button" size="icon-sm" variant="ghost"
                                aria-label={label + ' ' + row.name}
                                className={copied ? 'text-primary' : 'text-muted-foreground'}
                                onClick={() => $.copyToClipboard(row.key, row.id)} />}>
                                <Icon name={copied ? 'check' : 'copy'} size="xs" />
                              </TooltipTrigger>
                              <TooltipContent glass={false}>{label}</TooltipContent>
                            </Tooltip>
                          </div>
                        )
                      },
                      'cell-name': ({ row }: { row: ApiKey }) => (
                        <div className="flex min-w-0 max-w-full items-center gap-1.5 md:max-w-44">
                          <span className="truncate font-semibold" title={row.name}>{row.name}</span>
                          {(row.ip_whitelist?.length > 0 || row.ip_blacklist?.length > 0) && (
                            <span title={t('keys.ipRestrictionEnabled')} aria-label={t('keys.ipRestrictionEnabled')} role="img">
                              <Icon name="shield" size="sm" className="shrink-0 text-primary" />
                            </span>
                          )}
                        </div>
                      ),
                      'cell-group': ({ row }: { row: ApiKey }) => {
                        const group = keyGroupOptions(row)[0]
                        return group ? (
                          <div className="max-w-48 truncate" title={group.name}>
                            <GroupBadge name={group.name} platform={group.platform} subscriptionType={group.subscription_type}
                              rateMultiplier={group.rate_multiplier} userRateMultiplier={$.userGroupRates[group.id] ?? null}
                              effectiveRateMultiplier={group.effective_rate_multiplier ?? null} alwaysShowRate />
                          </div>
                        ) : <span className="text-muted-foreground">{t('keys.noGroup')}</span>
                      },
                      'cell-current_concurrency': ({ value }: { value: number }) => (
                        <span className="font-medium tabular-nums">{value ?? 0}</span>
                      ),
                      'cell-usage': ({ row }: { row: ApiKey }) => {
                        const stats = $.usageStats[row.id]
                        return (
                          <div className="min-w-36 space-y-1 py-2 text-left text-xs tabular-nums md:min-h-20">
                            <div className="flex justify-between gap-2">
                              <span className="text-muted-foreground">{t('keys.today')}</span>
                              {formatPoints(stats?.today_actual_cost ?? 0)}
                            </div>
                            <div className="flex justify-between gap-2">
                              <span className="text-muted-foreground">{t('keys.total')}</span>
                              {formatPoints(stats?.total_actual_cost ?? 0)}
                            </div>
                            {row.quota > 0 ? renderLimit(t('keys.quota'), row.quota_used, row.quota) : (
                              <div className="flex justify-between gap-2 text-muted-foreground">
                                <span>{t('keys.quota')}</span>{t('dashboard.platformQuota.noLimit')}
                              </div>
                            )}
                          </div>
                        )
                      },
                      'cell-rate_limit': ({ row }: { row: ApiKey }) => {
                        const limits = [
                          { period: '5h', used: row.usage_5h, limit: row.rate_limit_5h, resetAt: row.reset_5h_at },
                          { period: '1d', used: row.usage_1d, limit: row.rate_limit_1d, resetAt: row.reset_1d_at },
                          { period: '7d', used: row.usage_7d, limit: row.rate_limit_7d, resetAt: row.reset_7d_at },
                        ].filter(item => item.limit > 0)
                        if (!limits.length) return <span className="text-muted-foreground">—</span>
                        return (
                          <div className="min-w-36 space-y-2 py-2 text-left text-xs tabular-nums">
                            {limits.map(({ period, used, limit, resetAt }) => {
                              const reset = $.formatResetTime(resetAt)
                              return (
                                <div key={period}>
                                  {renderLimit(period, used, limit)}
                                  {reset && <span className="text-muted-foreground">{reset}</span>}
                                </div>
                              )
                            })}
                            {(row.usage_5h > 0 || row.usage_1d > 0 || row.usage_7d > 0) && (
                              <LiquidButton type="button" variant="ghost" size="sm" title={t('keys.resetRateLimitUsage')}
                                onClick={event => { event.stopPropagation(); confirmResetRateLimitFromTable(row) }}>
                                <Icon name="refresh" size="xs" />{t('keys.resetUsage')}
                              </LiquidButton>
                            )}
                          </div>
                        )
                      },
                      'cell-expires_at': ({ value }: { value: string | null }) => value
                        ? renderDate(value, new Date(value) < new Date())
                        : <span className="text-xs text-muted-foreground">{t('keys.noExpiration')}</span>,
                      'cell-status': ({ value }: { value: ApiKey['status'] }) => (
                        <LiquidBadge size="sm" variant={value === 'active' ? 'success' : value === 'quota_exhausted' ? 'warning'
                          : value === 'expired' ? 'destructive' : 'secondary'}>
                          {t('keys.status.' + value)}
                        </LiquidBadge>
                      ),
                      'cell-last_used_at': ({ value }: { value: string | null }) => value ? renderDate(value) : '—',
                      'cell-last_used_ip': ({ value }: { value: string | null }) => (
                        <span className="font-mono text-xs">{value || '—'}</span>
                      ),
                      'cell-created_at': ({ value }: { value: string }) => renderDate(value),
                      'cell-actions': ({ row }: { row: ApiKey }) => renderActions(row),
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
              pagination: () => (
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
              ),
            },
          })}
        />
      }
      <KeyEditorDialog
        show={showCreateModal.value || showEditModal.value}
        editing={showEditModal.value ? selectedKey.value : null}
        form={formData.value}
        groups={groups.value}
        rates={userGroupRates.value}
        customKeyError={customKeyError.value}
        saving={submitting.value}
        onClose={closeModals}
        onSubmit={handleSubmit}
        onResetQuota={confirmResetQuota}
        onResetRates={confirmResetRateLimit}
        onPreset={setExpirationDays}
      />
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
                        className: '',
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
                        className: '',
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
