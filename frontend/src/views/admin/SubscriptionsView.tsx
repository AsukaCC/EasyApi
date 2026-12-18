import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type {
  BulkAssignSubscriptionResult,
  ResetCardIssueResult,
  SubscriptionBulkAction,
  SubscriptionBulkActionResult,
  WeeklyResetResult,
} from '@/api/admin/subscriptions'
import type { PendingSubscription, UserSubscription, Group, GroupPlatform, SubscriptionType } from '@/types'
import type { SimpleUser } from '@/api/admin/usage'
import type { Column } from '@/components/common/types'
import { formatDateTimeToMinute, formatPointAmount, formatPoints } from '@/utils/format'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { useTableSelection } from '@/composables/useTableSelection'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import EmptyState from '@/components/common/EmptyState'
import Select from '@/components/common/Select'
import GroupBadge from '@/components/common/GroupBadge'
import GroupOptionItem from '@/components/common/GroupOptionItem'
import BulkSubscriptionActionDialog from '@/components/admin/subscription/BulkSubscriptionActionDialog'
import Icon from '@/components/icons/Icon'
import {
  getRemainingDurationParts,
  getRemainingExpiryDuration,
  isOneTimeDailyQuota,
  type RemainingDurationParts,
} from '@/utils/subscriptionQuota'
import { RouterLink } from '@/router/navigation'
import './SubscriptionsView.css'

import * as ui from '@/ui/view'

export default ui.view('SubscriptionsView', [], [], [], (ctx) => {
  const { t } = useI18n()

  type PointQuotaWindow = 'daily' | 'weekly' | 'monthly'

  function subscriptionUsagePoints(subscription: UserSubscription, window: PointQuotaWindow): number {
    return subscription[`${window}_usage_points`] ?? subscription[`${window}_usage_usd`] ?? 0
  }

  function subscriptionLimitPoints(subscription: UserSubscription, window: PointQuotaWindow): number | null {
    return (
      subscription.group?.[`${window}_limit_points`] ?? subscription.group?.[`${window}_limit_usd`] ?? null
    )
  }

  function formatPointRange(used: number, limit: number | null): string {
    return limit == null
      ? `${formatPointAmount(used)} / —`
      : `${formatPointAmount(used)} / ${formatPoints(limit)}`
  }
  const appStore = useAppStore()

  interface GroupOption {
    value: string
    label: string
    description: string | null
    platform: GroupPlatform
    subscriptionType: SubscriptionType
    rate: number
  }

  // Guide modal state
  const showGuideModal = ref(false)

  const guideActionRows = computed(() => [
    {
      action: t('admin.subscriptions.guide.actions.adjust'),
      desc: t('admin.subscriptions.guide.actions.adjustDesc'),
    },
    {
      action: t('admin.subscriptions.guide.actions.resetWeekly'),
      desc: t('admin.subscriptions.guide.actions.resetWeeklyDesc'),
    },
    {
      action: t('admin.subscriptions.guide.actions.revoke'),
      desc: t('admin.subscriptions.guide.actions.revokeDesc'),
    },
  ])

  // User column display mode: 'email' or 'username'
  const userColumnMode = ref<'email' | 'username'>('email')
  const USER_COLUMN_MODE_KEY = 'subscription-user-column-mode'

  const loadUserColumnMode = () => {
    try {
      const saved = localStorage.getItem(USER_COLUMN_MODE_KEY)
      if (saved === 'email' || saved === 'username') {
        userColumnMode.value = saved
      }
    } catch (e) {
      console.error('Failed to load user column mode:', e)
    }
  }

  const saveUserColumnMode = () => {
    try {
      localStorage.setItem(USER_COLUMN_MODE_KEY, userColumnMode.value)
    } catch (e) {
      console.error('Failed to save user column mode:', e)
    }
  }

  const setUserColumnMode = (mode: 'email' | 'username') => {
    userColumnMode.value = mode
    saveUserColumnMode()
  }

  // All available columns
  const allColumns = computed<Column[]>(() => [
    {
      key: 'user',
      label:
        userColumnMode.value === 'email'
          ? t('admin.subscriptions.columns.user')
          : t('admin.users.columns.username'),
      sortable: false,
    },
    { key: 'group', label: t('admin.subscriptions.columns.group'), sortable: false },
    { key: 'usage', label: t('admin.subscriptions.columns.usage'), sortable: false },
    { key: 'expires_at', label: t('admin.subscriptions.columns.expires'), sortable: true },
    { key: 'status', label: t('admin.subscriptions.columns.status'), sortable: true },
    { key: 'actions', label: t('admin.subscriptions.columns.actions'), sortable: false },
  ])

  // Columns that can be toggled (exclude user and actions which are always visible)
  const toggleableColumns = computed(() =>
    allColumns.value.filter((col) => col.key !== 'user' && col.key !== 'actions'),
  )

  // Hidden columns set
  const hiddenColumns = reactive<Set<string>>(new Set())

  // Default hidden columns
  const DEFAULT_HIDDEN_COLUMNS: string[] = []

  // localStorage key
  const HIDDEN_COLUMNS_KEY = 'subscription-hidden-columns'

  // Load saved column settings
  const loadSavedColumns = () => {
    try {
      const saved = localStorage.getItem(HIDDEN_COLUMNS_KEY)
      if (saved) {
        const parsed = JSON.parse(saved) as string[]
        parsed.forEach((key) => hiddenColumns.add(key))
      } else {
        DEFAULT_HIDDEN_COLUMNS.forEach((key) => hiddenColumns.add(key))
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
    } catch (e) {
      console.error('Failed to save columns:', e)
    }
  }

  // Toggle column visibility
  const toggleColumn = (key: string) => {
    if (hiddenColumns.has(key)) {
      hiddenColumns.delete(key)
    } else {
      hiddenColumns.add(key)
    }
    saveColumnsToStorage()
  }

  // Check if column is visible
  const isColumnVisible = (key: string) => !hiddenColumns.has(key)

  // Filtered columns for display
  const columns = computed<Column[]>(() =>
    allColumns.value.filter(
      (col) => col.key === 'user' || col.key === 'actions' || !hiddenColumns.has(col.key),
    ),
  )

  // Column dropdown state
  const showColumnDropdown = ref(false)
  const columnDropdownRef = ref<HTMLElement | null>(null)

  // Filter options
  const statusOptions = computed(() => [
    { value: '', label: t('admin.subscriptions.allStatus') },
    { value: 'active', label: t('admin.subscriptions.status.active') },
    { value: 'expired', label: t('admin.subscriptions.status.expired') },
    { value: 'revoked', label: t('admin.subscriptions.status.revoked') },
  ])

  const subscriptions = ref<UserSubscription[]>([])
  const pendingSubscriptions = ref<PendingSubscription[]>([])
  const pendingLoading = ref(false)
  const groups = ref<Group[]>([])
  const loading = ref(true)
  let abortController: AbortController | null = null

  const {
    selectedIds,
    selectedCount,
    setSelectedIds,
    clear: clearSelection,
    removeMany: removeSelectedIds,
  } = useTableSelection<UserSubscription>({
    rows: subscriptions,
    getId: (subscription) => subscription.id,
  })

  const handleSelectedKeysUpdate = (keys: Array<string | number>) => {
    const visibleIds = new Set(subscriptions.value.map((subscription) => subscription.id))
    setSelectedIds(keys.filter((key): key is string => typeof key === 'string' && visibleIds.has(key)))
  }

  const bulkActions: SubscriptionBulkAction[] = ['extend', 'reset_quota', 'revoke', 'restore']
  const bulkAction = ref<SubscriptionBulkAction | null>(null)
  const bulkSubscriptions = ref<UserSubscription[]>([])
  const bulkTargets = computed(() => {
    const selected = subscriptions.value.filter((subscription) => selectedIds.value.includes(subscription.id))
    return {
      extend: selected.filter((subscription) => ['active', 'expired'].includes(subscription.status)),
      reset_quota: selected.filter((subscription) => subscription.status === 'active'),
      revoke: selected.filter((subscription) => subscription.status === 'active'),
      restore: selected.filter((subscription) => subscription.status === 'revoked'),
    }
  })

  const openBulkAction = (action: SubscriptionBulkAction) => {
    if (loading.value || bulkTargets.value[action].length === 0) return
    bulkSubscriptions.value = [...bulkTargets.value[action]]
    bulkAction.value = action
  }

  const handleBulkCompleted = async (result: SubscriptionBulkActionResult) => {
    removeSelectedIds(result.results.filter((item) => item.success).map((item) => item.subscription_id))
    if (result.failed_count > 0) {
      appStore.showError(
        t('admin.subscriptions.bulk.result', { success: result.success_count, failed: result.failed_count }),
      )
    } else {
      appStore.showSuccess(
        t('admin.subscriptions.bulk.result', { success: result.success_count, failed: result.failed_count }),
      )
    }
    await Promise.all([loadSubscriptions(), loadPendingSubscriptions()])
  }

  // Toolbar user filter (fuzzy search -> select user_id)
  const filterUserKeyword = ref('')
  const filterUserResults = ref<SimpleUser[]>([])
  const filterUserLoading = ref(false)
  const showFilterUserDropdown = ref(false)
  const selectedFilterUser = ref<SimpleUser | null>(null)
  let filterUserSearchTimeout: ReturnType<typeof setTimeout> | null = null

  // User search state
  const userSearchKeyword = ref('')
  const userSearchResults = ref<SimpleUser[]>([])
  const userSearchLoading = ref(false)
  const showUserDropdown = ref(false)
  const selectedUser = ref<SimpleUser | null>(null)
  let userSearchTimeout: ReturnType<typeof setTimeout> | null = null

  const filters = reactive({
    status: 'active',
    group_id: '',
    platform: '',
    user_id: null as string | null,
  })

  // Sorting state
  const sortState = reactive({
    sort_by: 'created_at',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
    pages: 0,
  })

  const showAssignModal = ref(false)
  const showExtendModal = ref(false)
  const showRevokeDialog = ref(false)
  const showRestoreDialog = ref(false)
  const showResetQuotaConfirm = ref(false)
  const showIssueCardsModal = ref(false)
  const submitting = ref(false)
  const batchAssignEnabled = ref(false)
  const assignUsers = ref<SimpleUser[]>([])
  const batchAssignResult = ref<BulkAssignSubscriptionResult | null>(null)
  const issuingCards = ref(false)
  const resettingSubscription = ref<UserSubscription | null>(null)
  const resettingQuota = ref(false)
  const extendingSubscription = ref<UserSubscription | null>(null)
  const revokingSubscription = ref<UserSubscription | null>(null)
  const restoringSubscription = ref<UserSubscription | null>(null)

  interface OperationResultItem {
    subscription_id: string
    label: string
    success: boolean
    detail?: string
    error?: string
  }

  interface OperationResultState {
    kind: 'issue' | 'weekly'
    success_count: number
    failed_count: number
    total_issued: number
    items: OperationResultItem[]
  }

  const operationResult = ref<OperationResultState | null>(null)

  const operationResultTitle = computed(() => {
    if (!operationResult.value) return t('admin.subscriptions.operationResultTitle')
    return operationResult.value.kind === 'issue'
      ? t('admin.subscriptions.operationResultIssueTitle')
      : t('admin.subscriptions.operationResultWeeklyTitle')
  })

  const operationResultSummary = computed(() => {
    const result = operationResult.value
    if (!result) return ''
    return t('admin.subscriptions.operationResultSummary', {
      success: result.success_count,
      failed: result.failed_count,
    })
  })

  const issueCardsForm = reactive({
    quantity: 1,
    validity_days: 30,
  })

  const assignForm = reactive({
    user_id: null as string | null,
    group_id: null as string | null,
    validity_days: 30,
  })

  const extendForm = reactive({
    days: 30,
  })

  // Group options for filter (all groups)
  const groupOptions = computed(() => [
    { value: '', label: t('admin.subscriptions.allGroups') },
    ...groups.value.map((g) => ({ value: g.id.toString(), label: g.name })),
  ])

  const platformFilterOptions = computed(() => [
    { value: '', label: t('admin.subscriptions.allPlatforms') },
    { value: 'anthropic', label: 'Anthropic' },
    { value: 'openai', label: 'OpenAI' },
  ])

  // Group options for assign (only subscription type groups)
  const subscriptionGroupOptions = computed(() =>
    groups.value
      .filter((g) => g.subscription_type === 'subscription' && g.status === 'active')
      .map((g) => ({
        value: g.id,
        label: g.name,
        description: g.description,
        platform: g.platform,
        subscriptionType: g.subscription_type,
        rate: g.rate_multiplier,
      })),
  )

  const applyFilters = () => {
    clearSelection()
    pagination.page = 1
    loadSubscriptions()
    loadPendingSubscriptions()
  }

  const loadSubscriptions = async () => {
    if (abortController) {
      abortController.abort()
    }
    const requestController = new AbortController()
    abortController = requestController
    const { signal } = requestController

    loading.value = true
    try {
      const response = await adminAPI.subscriptions.list(
        pagination.page,
        pagination.page_size,
        {
          status: (filters.status as any) || undefined,
          group_id: filters.group_id || undefined,
          platform: filters.platform || undefined,
          user_id: filters.user_id || undefined,
          sort_by: sortState.sort_by,
          sort_order: sortState.sort_order,
        },
        {
          signal,
        },
      )
      if (signal.aborted || abortController !== requestController) return
      subscriptions.value = response.items
      const visibleIds = new Set(response.items.map((subscription) => subscription.id))
      setSelectedIds(selectedIds.value.filter((id) => visibleIds.has(id)))
      pagination.total = response.total
      pagination.pages = response.pages
    } catch (error: any) {
      if (signal.aborted || error?.name === 'AbortError' || error?.code === 'ERR_CANCELED') {
        return
      }
      appStore.showError(t('admin.subscriptions.failedToLoad'))
      console.error('Error loading subscriptions:', error)
    } finally {
      if (abortController === requestController) {
        loading.value = false
        abortController = null
      }
    }
  }

  const loadPendingSubscriptions = async () => {
    pendingLoading.value = true
    try {
      pendingSubscriptions.value = await adminAPI.subscriptions.listPending({
        user_id: filters.user_id || undefined,
        platform: filters.platform || undefined,
        group_id: filters.group_id || undefined,
      })
    } catch (error) {
      console.error('Error loading pending subscriptions:', error)
      appStore.showError(t('admin.subscriptions.failedToLoad'))
    } finally {
      pendingLoading.value = false
    }
  }

  const loadGroups = async () => {
    try {
      groups.value = await adminAPI.groups.getAll()
    } catch (error) {
      console.error('Error loading groups:', error)
    }
  }

  // Toolbar user filter search with debounce
  const debounceSearchFilterUsers = () => {
    if (filterUserSearchTimeout) {
      clearTimeout(filterUserSearchTimeout)
    }
    filterUserSearchTimeout = setTimeout(searchFilterUsers, 300)
  }

  const searchFilterUsers = async () => {
    const keyword = filterUserKeyword.value.trim()

    // Clear active user filter if user modified the search keyword
    if (selectedFilterUser.value && keyword !== selectedFilterUser.value.email) {
      selectedFilterUser.value = null
      filters.user_id = null
      applyFilters()
    }

    if (!keyword) {
      filterUserResults.value = []
      return
    }

    filterUserLoading.value = true
    try {
      filterUserResults.value = await adminAPI.usage.searchUsers(keyword)
    } catch (error) {
      console.error('Failed to search users:', error)
      filterUserResults.value = []
    } finally {
      filterUserLoading.value = false
    }
  }

  const selectFilterUser = (user: SimpleUser) => {
    selectedFilterUser.value = user
    filterUserKeyword.value = user.email
    showFilterUserDropdown.value = false
    filters.user_id = user.id
    applyFilters()
  }

  const clearFilterUser = () => {
    selectedFilterUser.value = null
    filterUserKeyword.value = ''
    filterUserResults.value = []
    showFilterUserDropdown.value = false
    filters.user_id = null
    applyFilters()
  }

  // User search with debounce
  const debounceSearchUsers = () => {
    // Invalidate the assignment target before the debounced search runs.
    if (selectedUser.value && userSearchKeyword.value.trim() !== selectedUser.value.email) {
      selectedUser.value = null
      assignForm.user_id = null
    }
    if (userSearchTimeout) {
      clearTimeout(userSearchTimeout)
    }
    userSearchTimeout = setTimeout(searchUsers, 300)
  }

  const searchUsers = async () => {
    const keyword = userSearchKeyword.value.trim()

    if (!keyword) {
      userSearchResults.value = []
      return
    }

    userSearchLoading.value = true
    try {
      const response = await adminAPI.users.list(1, 30, {
        search: keyword,
        sort_by: 'email',
        sort_order: 'asc',
      })
      userSearchResults.value = response.items.map((user) => ({
        id: user.id,
        email: user.email,
        deleted: false,
      }))
    } catch (error) {
      console.error('Failed to search users:', error)
      userSearchResults.value = []
    } finally {
      userSearchLoading.value = false
    }
  }

  const selectUser = (user: SimpleUser) => {
    if (submitting.value) return
    if (batchAssignEnabled.value) {
      if (assignUsers.value.length < 100 && !assignUsers.value.some((selected) => selected.id === user.id)) {
        assignUsers.value = [...assignUsers.value, user]
      }
      userSearchKeyword.value = ''
      userSearchResults.value = []
      showUserDropdown.value = false
      return
    }
    selectedUser.value = user
    userSearchKeyword.value = user.email
    showUserDropdown.value = false
    assignForm.user_id = user.id
  }

  const clearUserSelection = () => {
    selectedUser.value = null
    userSearchKeyword.value = ''
    userSearchResults.value = []
    assignForm.user_id = null
  }

  const resetAssignUsers = () => {
    clearUserSelection()
    assignUsers.value = []
    batchAssignResult.value = null
  }

  const handlePageChange = (page: number) => {
    clearSelection()
    pagination.page = page
    loadSubscriptions()
    loadPendingSubscriptions()
  }

  const handlePageSizeChange = (pageSize: number) => {
    clearSelection()
    pagination.page_size = pageSize
    pagination.page = 1
    loadSubscriptions()
  }

  const handleSort = (key: string, order: 'asc' | 'desc') => {
    clearSelection()
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    loadSubscriptions()
  }

  const closeAssignModal = () => {
    if (submitting.value) return
    showAssignModal.value = false
    batchAssignEnabled.value = false
    assignUsers.value = []
    batchAssignResult.value = null
    assignForm.user_id = null
    assignForm.group_id = null
    assignForm.validity_days = 30
    // Clear user search state
    selectedUser.value = null
    userSearchKeyword.value = ''
    userSearchResults.value = []
    showUserDropdown.value = false
  }

  const handleAssignSubscription = async () => {
    if (submitting.value) return
    if (batchAssignEnabled.value ? assignUsers.value.length === 0 : !assignForm.user_id) {
      appStore.showError(t('admin.subscriptions.pleaseSelectUser'))
      return
    }
    if (!assignForm.group_id) {
      appStore.showError(t('admin.subscriptions.pleaseSelectGroup'))
      return
    }
    if (
      !Number.isInteger(assignForm.validity_days) ||
      assignForm.validity_days < 1 ||
      assignForm.validity_days > 36500
    ) {
      appStore.showError(t('admin.subscriptions.validityDaysRequired'))
      return
    }

    submitting.value = true
    try {
      if (batchAssignEnabled.value) {
        batchAssignResult.value = await adminAPI.subscriptions.bulkAssign({
          user_ids: assignUsers.value.map((user) => user.id),
          group_id: assignForm.group_id,
          validity_days: assignForm.validity_days,
        })
        const result = batchAssignResult.value
        const successfulUserIDs = new Set(
          Object.entries(result.statuses ?? {})
            .filter(([, status]) => status !== 'failed')
            .map(([userID]) => userID),
        )
        if (successfulUserIDs.size === 0) {
          result.subscriptions.forEach((subscription) => successfulUserIDs.add(subscription.user_id))
        }
        assignUsers.value = assignUsers.value.filter((user) => !successfulUserIDs.has(user.id))
        if (result.failed_count > 0) {
          appStore.showError(
            t('admin.subscriptions.batchAssign.result', {
              success: result.success_count,
              failed: result.failed_count,
            }),
          )
        } else {
          appStore.showSuccess(
            t('admin.subscriptions.batchAssign.result', {
              success: result.success_count,
              failed: result.failed_count,
            }),
          )
        }
        await Promise.all([loadSubscriptions(), loadPendingSubscriptions()])
        return
      }
      const grant = await adminAPI.subscriptions.assign({
        user_id: assignForm.user_id!,
        group_id: assignForm.group_id!,
        validity_days: assignForm.validity_days,
      })
      appStore.showSuccess(
        grant.activation_status === 'pending'
          ? t('admin.subscriptions.subscriptionQueued')
          : t('admin.subscriptions.subscriptionAssigned'),
      )
      submitting.value = false
      closeAssignModal()
      await Promise.all([loadSubscriptions(), loadPendingSubscriptions()])
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.subscriptions.failedToAssign'))
      console.error('Error assigning subscription:', error)
    } finally {
      submitting.value = false
    }
  }

  const handleExtend = (subscription: UserSubscription) => {
    extendingSubscription.value = subscription
    extendForm.days = 30
    showExtendModal.value = true
  }

  const closeExtendModal = () => {
    showExtendModal.value = false
    extendingSubscription.value = null
  }

  const handleExtendSubscription = async () => {
    if (!extendingSubscription.value) return

    // 前端验证：调整后的过期时间必须在未来
    if (extendingSubscription.value.expires_at) {
      const expiresAt = new Date(extendingSubscription.value.expires_at)
      const newExpiresAt = new Date(expiresAt.getTime() + extendForm.days * 24 * 60 * 60 * 1000)
      if (newExpiresAt <= new Date()) {
        appStore.showError(t('admin.subscriptions.adjustWouldExpire'))
        return
      }
    }

    submitting.value = true
    try {
      await adminAPI.subscriptions.extend(extendingSubscription.value.id, {
        days: extendForm.days,
      })
      appStore.showSuccess(t('admin.subscriptions.subscriptionAdjusted'))
      closeExtendModal()
      loadSubscriptions()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.subscriptions.failedToAdjust'))
      console.error('Error adjusting subscription:', error)
    } finally {
      submitting.value = false
    }
  }

  const handleRevoke = (subscription: UserSubscription) => {
    revokingSubscription.value = subscription
    showRevokeDialog.value = true
  }

  const confirmRevoke = async () => {
    if (!revokingSubscription.value) return

    try {
      await adminAPI.subscriptions.revoke(revokingSubscription.value.id)
      appStore.showSuccess(t('admin.subscriptions.subscriptionRevoked'))
      showRevokeDialog.value = false
      revokingSubscription.value = null
      loadSubscriptions()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.subscriptions.failedToRevoke'))
      console.error('Error revoking subscription:', error)
    }
  }

  const handleRestore = (subscription: UserSubscription) => {
    restoringSubscription.value = subscription
    showRestoreDialog.value = true
  }

  const confirmRestore = async () => {
    if (!restoringSubscription.value) return

    try {
      await adminAPI.subscriptions.restore(restoringSubscription.value.id)
      appStore.showSuccess(t('admin.subscriptions.subscriptionRestored'))
      showRestoreDialog.value = false
      restoringSubscription.value = null
      loadSubscriptions()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.subscriptions.failedToRestore'))
      console.error('Error restoring subscription:', error)
    }
  }

  const handleResetQuota = (subscription: UserSubscription) => {
    setSelectedIds([subscription.id])
    resettingSubscription.value = subscription
    showResetQuotaConfirm.value = true
  }

  const openBulkResetWeekly = () => {
    if (selectedCount.value <= 0) return
    resettingSubscription.value = null
    showResetQuotaConfirm.value = true
  }

  const resetWeeklyConfirmMessage = computed(() => {
    if (resettingSubscription.value) {
      return t('admin.subscriptions.resetWeeklyConfirmSingle', {
        user: resettingSubscription.value.user?.email || resettingSubscription.value.id,
      })
    }
    return t('admin.subscriptions.resetWeeklyConfirm', { count: selectedCount.value })
  })

  const closeIssueCardsModal = () => {
    if (issuingCards.value) return
    showIssueCardsModal.value = false
    issueCardsForm.quantity = 1
    issueCardsForm.validity_days = 30
  }

  const subscriptionResultLabel = (subscriptionId: string): string => {
    const subscription = subscriptions.value.find((item) => item.id === subscriptionId)
    if (!subscription) return subscriptionId
    const email = subscription.user?.email
    const group = subscription.group?.name
    if (email && group) return `${email} · ${group}`
    return email || group || subscriptionId
  }

  const setIssueOperationResult = (result: ResetCardIssueResult) => {
    operationResult.value = {
      kind: 'issue',
      success_count: result.success_count,
      failed_count: result.failed_count,
      total_issued: result.total_issued,
      items: result.items.map((item) => ({
        subscription_id: item.subscription_id,
        label: subscriptionResultLabel(item.subscription_id),
        success: item.success,
        detail: item.success
          ? t('admin.subscriptions.operationResultIssuedDetail', { count: item.issued_count })
          : undefined,
        error: item.success ? undefined : item.error_code || item.error || t('common.error'),
      })),
    }
  }

  const setWeeklyOperationResult = (result: WeeklyResetResult) => {
    operationResult.value = {
      kind: 'weekly',
      success_count: result.success_count,
      failed_count: result.failed_count,
      total_issued: 0,
      items: result.items.map((item) => ({
        subscription_id: item.subscription_id,
        label: subscriptionResultLabel(item.subscription_id),
        success: item.success,
        detail: item.success
          ? t('admin.subscriptions.operationResultResetDetail', {
              resetAt: item.reset_at ? formatDateTimeToMinute(item.reset_at) : t('common.unknown'),
              endAt: item.weekly_window_end
                ? formatDateTimeToMinute(item.weekly_window_end)
                : t('common.unknown'),
            })
          : undefined,
        error: item.success ? undefined : item.error_code || item.error || t('common.error'),
      })),
    }
  }

  const closeOperationResult = () => {
    operationResult.value = null
  }

  const issueResetCards = async () => {
    if (selectedCount.value <= 0 || issuingCards.value) return
    if (
      !Number.isInteger(issueCardsForm.quantity) ||
      issueCardsForm.quantity < 1 ||
      issueCardsForm.quantity > 1000
    ) {
      appStore.showError(t('admin.subscriptions.resetCardQuantityInvalid'))
      return
    }
    if (
      !Number.isInteger(issueCardsForm.validity_days) ||
      issueCardsForm.validity_days < 1 ||
      issueCardsForm.validity_days > 3650
    ) {
      appStore.showError(t('admin.subscriptions.resetCardValidityInvalid'))
      return
    }
    issuingCards.value = true
    try {
      const result = await adminAPI.subscriptions.issueResetCards({
        subscription_ids: selectedIds.value,
        quantity: issueCardsForm.quantity,
        validity_days: issueCardsForm.validity_days,
      })
      if (result.failed_count > 0) {
        appStore.showError(
          t('admin.subscriptions.issueResetCardsPartial', {
            success: result.success_count,
            failed: result.failed_count,
          }),
        )
      } else {
        appStore.showSuccess(t('admin.subscriptions.issueResetCardsSuccess', { count: result.total_issued }))
      }
      setIssueOperationResult(result)
      showIssueCardsModal.value = false
      issueCardsForm.quantity = 1
      issueCardsForm.validity_days = 30
      clearSelection()
      await loadSubscriptions()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.subscriptions.issueResetCardsFailed'))
      console.error('Error issuing reset cards:', error)
    } finally {
      issuingCards.value = false
    }
  }

  const confirmResetQuota = async () => {
    const ids = resettingSubscription.value ? [resettingSubscription.value.id] : selectedIds.value
    if (ids.length === 0) return
    if (resettingQuota.value) return
    resettingQuota.value = true
    try {
      const result = await adminAPI.subscriptions.resetWeekly(ids)
      if (result.failed_count > 0) {
        appStore.showError(
          t('admin.subscriptions.resetWeeklyPartial', {
            success: result.success_count,
            failed: result.failed_count,
          }),
        )
      } else {
        appStore.showSuccess(t('admin.subscriptions.resetWeeklySuccess', { count: result.success_count }))
      }
      setWeeklyOperationResult(result)
      showResetQuotaConfirm.value = false
      resettingSubscription.value = null
      clearSelection()
      await loadSubscriptions()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.subscriptions.failedToResetWeekly'))
      console.error('Error resetting quota:', error)
    } finally {
      resettingQuota.value = false
    }
  }

  // Helper functions
  const getDaysRemaining = (expiresAt: string): number | null => {
    const now = new Date()
    const expires = new Date(expiresAt)
    const diff = expires.getTime() - now.getTime()
    if (diff < 0) return null
    return Math.ceil(diff / (1000 * 60 * 60 * 24))
  }

  const formatRemainingExpiry = (expiresAt: string): string | null => {
    const duration = getRemainingExpiryDuration(expiresAt)
    if (!duration) return null
    if (duration.unit === 'days') {
      return t('admin.subscriptions.daysRemaining', { days: duration.days })
    }
    if (duration.hours) {
      return t('admin.subscriptions.hoursMinutesRemaining', {
        hours: duration.hours,
        minutes: duration.minutes,
      })
    }
    return t('admin.subscriptions.minutesRemaining', { minutes: duration.minutes })
  }

  const isExpiringSoon = (expiresAt: string): boolean => {
    const days = getDaysRemaining(expiresAt)
    return days !== null && days <= 7
  }

  const getProgressWidth = (used: number | null | undefined, limit: number | null): string => {
    if (!limit || limit === 0) return '0%'
    const usedValue = used ?? 0
    const percentage = Math.min((usedValue / limit) * 100, 100)
    return `${percentage}%`
  }

  const getProgressClass = (used: number | null | undefined, limit: number | null): string => {
    if (!limit || limit === 0) return 'status-fill--neutral'
    const usedValue = used ?? 0
    const percentage = (usedValue / limit) * 100
    if (percentage >= 90) return 'status-fill--danger'
    if (percentage >= 70) return 'status-fill--warning'
    return 'status-fill--success'
  }

  const formatResetDuration = (parts: RemainingDurationParts): string => {
    if (parts.days > 0) {
      return t('admin.subscriptions.resetInDaysHours', { days: parts.days, hours: parts.hours })
    }

    if (parts.hours > 0) {
      return t('admin.subscriptions.resetInHoursMinutes', { hours: parts.hours, minutes: parts.minutes })
    }

    return t('admin.subscriptions.resetInMinutes', { minutes: parts.minutes })
  }

  const formatQuotaEndDuration = (parts: RemainingDurationParts): string => {
    if (parts.days > 0) {
      return t('admin.subscriptions.quotaEndsInDaysHours', { days: parts.days, hours: parts.hours })
    }

    if (parts.hours > 0) {
      return t('admin.subscriptions.quotaEndsInHoursMinutes', { hours: parts.hours, minutes: parts.minutes })
    }

    return t('admin.subscriptions.quotaEndsInMinutes', { minutes: parts.minutes })
  }

  const formatDailyUsageWindow = (subscription: UserSubscription): string => {
    if (isOneTimeDailyQuota(subscription) && subscription.expires_at) {
      const parts = getRemainingDurationParts(subscription.expires_at)
      return parts ? formatQuotaEndDuration(parts) : t('admin.subscriptions.windowNotActive')
    }

    return formatResetTime(subscription.daily_window_start, 'daily')
  }

  // Format reset time based on window start and period type
  const formatResetTime = (windowStart: string | null, period: 'daily' | 'weekly' | 'monthly'): string => {
    if (!windowStart) return t('admin.subscriptions.windowNotActive')

    const start = new Date(windowStart)
    const now = new Date()

    // Calculate reset time based on period
    let resetTime: Date
    switch (period) {
      case 'daily':
        resetTime = new Date(start.getTime() + 24 * 60 * 60 * 1000)
        break
      case 'weekly':
        resetTime = new Date(start.getTime() + 7 * 24 * 60 * 60 * 1000)
        break
      case 'monthly':
        resetTime = new Date(start.getTime() + 30 * 24 * 60 * 60 * 1000)
        break
    }

    const parts = getRemainingDurationParts(resetTime, now)

    return parts ? formatResetDuration(parts) : t('admin.subscriptions.windowNotActive')
  }

  // Handle click outside to close dropdowns
  const handleClickOutside = (event: MouseEvent) => {
    const target = event.target as HTMLElement
    if (!target.closest('[data-assign-user-search]')) showUserDropdown.value = false
    if (!target.closest('[data-filter-user-search]')) showFilterUserDropdown.value = false
    if (columnDropdownRef.value && !columnDropdownRef.value.contains(target)) {
      showColumnDropdown.value = false
    }
  }

  onMounted(() => {
    loadUserColumnMode()
    loadSavedColumns()
    loadSubscriptions()
    loadPendingSubscriptions()
    loadGroups()
    document.addEventListener('click', handleClickOutside)
  })

  onUnmounted(() => {
    document.removeEventListener('click', handleClickOutside)
    if (filterUserSearchTimeout) {
      clearTimeout(filterUserSearchTimeout)
    }
    if (userSearchTimeout) {
      clearTimeout(userSearchTimeout)
    }
  })

  const $ = ui.bindings({
    loadSubscriptions,
    loading,
    t,
    showColumnDropdown,
    setUserColumnMode,
    userColumnMode,
    toggleableColumns,
    toggleColumn,
    isColumnVisible,
    showGuideModal,
    showAssignModal,
    debounceSearchFilterUsers,
    showFilterUserDropdown,
    filterUserKeyword,
    clearFilterUser,
    selectedFilterUser,
    filterUserLoading,
    filterUserResults,
    selectFilterUser,
    statusOptions,
    applyFilters,
    filters,
    groupOptions,
    platformFilterOptions,
    selectedCount,
    bulkActions,
    bulkTargets,
    openBulkAction,
    showIssueCardsModal,
    openBulkResetWeekly,
    clearSelection,
    columns,
    subscriptions,
    selectedIds,
    handleSelectedKeysUpdate,
    handleSort,
    getProgressClass,
    subscriptionUsagePoints,
    subscriptionLimitPoints,
    getProgressWidth,
    formatPointRange,
    formatDailyUsageWindow,
    formatDateTimeToMinute,
    formatResetTime,
    isExpiringSoon,
    formatRemainingExpiry,
    handleExtend,
    handleResetQuota,
    resettingQuota,
    resettingSubscription,
    handleRevoke,
    handleRestore,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    bulkAction,
    bulkSubscriptions,
    handleBulkCompleted,
    pendingLoading,
    loadPendingSubscriptions,
    pendingSubscriptions,
    submitting,
    closeAssignModal,
    batchAssignResult,
    batchAssignEnabled,
    assignUsers,
    handleAssignSubscription,
    resetAssignUsers,
    debounceSearchUsers,
    showUserDropdown,
    userSearchKeyword,
    clearUserSelection,
    selectedUser,
    userSearchLoading,
    userSearchResults,
    selectUser,
    subscriptionGroupOptions,
    assignForm,
    closeIssueCardsModal,
    issuingCards,
    issueResetCards,
    issueCardsForm,
    showExtendModal,
    closeExtendModal,
    extendingSubscription,
    handleExtendSubscription,
    getDaysRemaining,
    extendForm,
    showRevokeDialog,
    revokingSubscription,
    confirmRevoke,
    showRestoreDialog,
    restoringSubscription,
    confirmRestore,
    showResetQuotaConfirm,
    resetWeeklyConfirmMessage,
    confirmResetQuota,
    operationResult,
    operationResultTitle,
    closeOperationResult,
    operationResultSummary,
    guideActionRows,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-7e332c212': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-7e332c212': '',
                    variant: 'outline',
                    onClick: $.loadSubscriptions,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-7e332c212': '',
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-admin-subscriptions-view__icon-8' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <div
                  {...ui.dom({
                    'data-s-7e332c212': '',
                    className: 'views-admin-subscriptions-view__panel-9 filter-toolbar',
                    ref: ctx.attach('columnDropdownRef', columnDropdownRef),
                  })}
                >
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-7e332c212': '',
                        variant: 'outline',
                        onClick: () => {
                          $.showColumnDropdown = !$.showColumnDropdown
                        },
                        className: 'views-admin-subscriptions-view__action-3 btn btn-secondary',
                        title: $.t('admin.users.columnSettings'),
                      })}
                    >
                      {
                        <svg
                          {...ui.dom({
                            'data-s-7e332c212': '',
                            className: 'views-admin-subscriptions-view__icon-2',
                            fill: 'none',
                            stroke: 'currentColor',
                            viewBox: '0 0 24 24',
                            strokeWidth: '1.5',
                          })}
                        >
                          {
                            <path
                              data-s-7e332c212=""
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              d="M9 4.5v15m6-15v15m-10.875 0h15.75c.621 0 1.125-.504 1.125-1.125V5.625c0-.621-.504-1.125-1.125-1.125H4.125C3.504 4.5 3 5.004 3 5.625v12.75c0 .621.504 1.125 1.125 1.125z"
                            />
                          }
                        </svg>
                      }
                      {
                        <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-3">
                          {ui.text($.t('admin.users.columnSettings'))}
                        </span>
                      }
                    </LiquidButton>
                  }
                  {$.showColumnDropdown ? (
                    <div
                      data-s-7e332c212=""
                      className="views-admin-subscriptions-view__panel-10 dropdown dropdown--menu"
                    >
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-11">
                          {
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-12">
                              {
                                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-13">
                                  {ui.text($.t('admin.subscriptions.columns.user'))}
                                </div>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-7e332c212': '',
                                    variant: 'ghost',
                                    onClick: () => {
                                      $.setUserColumnMode('email')
                                    },
                                    className: 'views-admin-subscriptions-view__action-4 dropdown-item',
                                  })}
                                >
                                  {
                                    <span data-s-7e332c212="">
                                      {ui.text($.t('admin.users.columns.email'))}
                                    </span>
                                  }
                                  {$.userColumnMode === 'email' ? (
                                    <Icon
                                      {...ui.props({
                                        'data-s-7e332c212': '',
                                        name: 'check',
                                        size: 'sm',
                                        className: 'views-admin-subscriptions-view__icon-3',
                                      })}
                                    />
                                  ) : null}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-7e332c212': '',
                                    variant: 'ghost',
                                    onClick: () => {
                                      $.setUserColumnMode('username')
                                    },
                                    className: 'views-admin-subscriptions-view__action-4 dropdown-item',
                                  })}
                                >
                                  {
                                    <span data-s-7e332c212="">
                                      {ui.text($.t('admin.users.columns.username'))}
                                    </span>
                                  }
                                  {$.userColumnMode === 'username' ? (
                                    <Icon
                                      {...ui.props({
                                        'data-s-7e332c212': '',
                                        name: 'check',
                                        size: 'sm',
                                        className: 'views-admin-subscriptions-view__icon-3',
                                      })}
                                    />
                                  ) : null}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {ui.list($.toggleableColumns, (col) => (
                            <LiquidButton
                              key={col.key}
                              {...ui.props({
                                'data-s-7e332c212': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.toggleColumn(col.key)
                                },
                                className: 'views-admin-subscriptions-view__action-4 dropdown-item',
                              })}
                            >
                              {<span data-s-7e332c212="">{ui.text(col.label)}</span>}
                              {$.isColumnVisible(col.key) ? (
                                <Icon
                                  {...ui.props({
                                    'data-s-7e332c212': '',
                                    name: 'check',
                                    size: 'sm',
                                    className: 'views-admin-subscriptions-view__icon-3',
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
                <LiquidButton
                  {...ui.props({
                    'data-s-7e332c212': '',
                    variant: 'outline',
                    onClick: () => {
                      $.showGuideModal = true
                    },
                    className: 'btn btn-secondary',
                    title: $.t('admin.subscriptions.guide.showGuide'),
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-7e332c212': '', name: 'questionCircle', size: 'md' })} />}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-7e332c212': '',
                    onClick: () => {
                      $.showAssignModal = true
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-7e332c212': '',
                        name: 'plus',
                        size: 'md',
                        className: 'views-admin-subscriptions-view__icon-4',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.subscriptions.assignSubscription'))}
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
            'data-s-7e332c212': '',
            className: 'subscriptions-table-layout',
            slots: {
              filters: () => (
                <div data-s-7e332c212="" className="toolbar-surface toolbar-row">
                  {
                    <div data-s-7e332c212="" className="toolbar-group toolbar-group--grow">
                      {
                        <div
                          {...ui.dom({
                            'data-s-7e332c212': '',
                            className: 'views-admin-subscriptions-view__panel-3',
                            'data-filter-user-search': true,
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-7e332c212': '',
                                name: 'search',
                                size: 'md',
                                className: 'views-admin-subscriptions-view__icon',
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-7e332c212': '',
                                  type: 'text',
                                  placeholder: $.t('admin.users.searchUsers'),
                                  className: 'views-admin-subscriptions-view__field input',
                                  onInput: $.debounceSearchFilterUsers,
                                  onFocus: () => {
                                    $.showFilterUserDropdown = true
                                  },
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.filterUserKeyword,
                                  ($next: any) => {
                                    $.filterUserKeyword = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {$.selectedFilterUser ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-7e332c212': '',
                                variant: 'ghost',
                                onClick: $.clearFilterUser,
                                type: 'button',
                                className: 'views-admin-subscriptions-view__action',
                                title: $.t('common.clear'),
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-7e332c212': '',
                                    name: 'x',
                                    size: 'sm',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </LiquidButton>
                          ) : null}
                          {$.showFilterUserDropdown &&
                          ($.filterUserResults.length > 0 || $.filterUserKeyword) ? (
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-4">
                              {$.filterUserLoading ? (
                                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-5">
                                  {ui.text($.t('common.loading'))}
                                </div>
                              ) : $.filterUserResults.length === 0 && $.filterUserKeyword ? (
                                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-5">
                                  {ui.text($.t('common.noOptionsFound'))}
                                </div>
                              ) : null}
                              {ui.list($.filterUserResults, (user) => (
                                <LiquidButton
                                  key={user.id}
                                  {...ui.props({
                                    'data-s-7e332c212': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    onClick: () => {
                                      $.selectFilterUser(user)
                                    },
                                    className: 'views-admin-subscriptions-view__action-2',
                                  })}
                                >
                                  {
                                    <span
                                      data-s-7e332c212=""
                                      className="views-admin-subscriptions-view__text"
                                    >
                                      {ui.text(user.email)}
                                    </span>
                                  }
                                  {
                                    <span
                                      data-s-7e332c212=""
                                      className="views-admin-subscriptions-view__text-2"
                                    >
                                      {'#'}
                                      {ui.text(user.id)}
                                    </span>
                                  }
                                </LiquidButton>
                              ))}
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-6">
                          {
                            <Select
                              {...ui.props({
                                'data-s-7e332c212': '',
                                options: $.statusOptions,
                                placeholder: $.t('admin.subscriptions.allStatus'),
                                onChange: $.applyFilters,
                                modelValue: $.filters.status,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.status = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-7">
                          {
                            <Select
                              {...ui.props({
                                'data-s-7e332c212': '',
                                options: $.groupOptions,
                                placeholder: $.t('admin.subscriptions.allGroups'),
                                onChange: $.applyFilters,
                                modelValue: $.filters.group_id,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.group_id = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-6">
                          {
                            <Select
                              {...ui.props({
                                'data-s-7e332c212': '',
                                options: $.platformFilterOptions,
                                placeholder: $.t('admin.subscriptions.allPlatforms'),
                                onChange: $.applyFilters,
                                modelValue: $.filters.platform,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.platform = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {$.selectedCount > 0 ? (
                    <div data-s-7e332c212="" className="subscription-bulk-actions">
                      {
                        <span data-s-7e332c212="" className="subscription-bulk-actions__count">
                          {ui.text(
                            $.t('admin.subscriptions.selectedCount', {
                              count: $.selectedCount,
                            }),
                          )}
                        </span>
                      }
                      {ui.list($.bulkActions, (action) => (
                        <LiquidButton
                          key={action}
                          {...ui.props({
                            'data-s-7e332c212': '',
                            variant: 'ghost',
                            type: 'button',
                            className:
                              action === 'revoke' ? 'btn btn-danger btn-sm' : 'btn btn-secondary btn-sm',
                            disabled: $.loading || $.bulkTargets[action].length === 0,
                            onClick: () => {
                              $.openBulkAction(action)
                            },
                          })}
                        >
                          {ui.text($.t('admin.subscriptions.bulk.' + action))}
                          {' ('}
                          {ui.text($.bulkTargets[action].length)}
                          {') '}
                        </LiquidButton>
                      ))}
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-7e332c212': '',
                            variant: 'outline',
                            size: 'sm',
                            type: 'button',
                            className: 'btn btn-secondary btn-sm',
                            onClick: () => {
                              $.showIssueCardsModal = true
                            },
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-7e332c212': '', name: 'plus', size: 'sm' })} />}{' '}
                          {ui.text($.t('admin.subscriptions.issueResetCards'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-7e332c212': '',
                            variant: 'outline',
                            size: 'sm',
                            type: 'button',
                            className: 'btn btn-secondary btn-sm',
                            onClick: $.openBulkResetWeekly,
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-7e332c212': '', name: 'refresh', size: 'sm' })} />}{' '}
                          {ui.text($.t('admin.subscriptions.resetWeekly'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-7e332c212': '',
                            variant: 'outline',
                            size: 'sm',
                            type: 'button',
                            className: 'btn btn-secondary btn-sm',
                            onClick: $.clearSelection,
                          })}
                        >
                          {ui.text($.t('admin.subscriptions.bulk.clearSelection'))}
                        </LiquidButton>
                      }
                    </div>
                  ) : null}
                </div>
              ),
              table: () => (
                <DataTable
                  {...ui.props({
                    'data-s-7e332c212': '',
                    columns: $.columns,
                    data: $.subscriptions,
                    loading: $.loading,
                    selectable: true,
                    rowKey: 'id',
                    selectedKeys: $.selectedIds,
                    selectionLabel: (row: UserSubscription) => row.user?.email || row.id,
                    onUpdateSelectedKeys: $.handleSelectedKeysUpdate,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    onSort: $.handleSort,
                    slots: {
                      'cell-user': ({ row }: any) => (
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-14">
                          {
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-15">
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-4">
                                  {ui.text(
                                    $.userColumnMode === 'email'
                                      ? row.user?.email?.charAt(0).toUpperCase() || '?'
                                      : row.user?.username?.charAt(0).toUpperCase() || '?',
                                  )}
                                </span>
                              }
                            </div>
                          }
                          {
                            <span data-s-7e332c212="" className="views-admin-subscriptions-view__text">
                              {ui.text(
                                $.userColumnMode === 'email'
                                  ? row.user?.email ||
                                      $.t('admin.redeem.userPrefix', {
                                        id: row.user_id,
                                      })
                                  : row.user?.username || '-',
                              )}
                            </span>
                          }
                        </div>
                      ),
                      'cell-group': ({ row }: any) =>
                        row.group ? (
                          <GroupBadge
                            {...ui.props({
                              'data-s-7e332c212': '',
                              name: row.group.name,
                              platform: row.group.platform,
                              subscriptionType: row.group.subscription_type,
                              rateMultiplier: row.group.rate_multiplier,
                              showRate: false,
                            })}
                          />
                        ) : (
                          <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-5">
                            {'-'}
                          </span>
                        ),
                      'cell-usage': ({ row }: any) => (
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-16">
                          {$.subscriptionLimitPoints(row, 'daily') ? (
                            <div data-s-7e332c212="" className="usage-row">
                              {
                                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-14">
                                  {
                                    <span data-s-7e332c212="" className="usage-label">
                                      {ui.text($.t('admin.subscriptions.daily'))}
                                    </span>
                                  }
                                  {
                                    <div
                                      data-s-7e332c212=""
                                      className="views-admin-subscriptions-view__panel-17"
                                    >
                                      {
                                        <div
                                          {...ui.dom({
                                            'data-s-7e332c212': '',
                                            className: [
                                              'views-admin-subscriptions-view__panel-18',
                                              $.getProgressClass(
                                                $.subscriptionUsagePoints(row, 'daily'),
                                                $.subscriptionLimitPoints(row, 'daily'),
                                              ),
                                            ],
                                            style: {
                                              width: $.getProgressWidth(
                                                $.subscriptionUsagePoints(row, 'daily'),
                                                $.subscriptionLimitPoints(row, 'daily'),
                                              ),
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <span data-s-7e332c212="" className="usage-amount">
                                      {ui.text(
                                        $.formatPointRange(
                                          $.subscriptionUsagePoints(row, 'daily'),
                                          $.subscriptionLimitPoints(row, 'daily'),
                                        ),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                              {row.daily_window_start ? (
                                <div data-s-7e332c212="" className="reset-info">
                                  {
                                    <svg
                                      {...ui.dom({
                                        'data-s-7e332c212': '',
                                        className: 'views-admin-subscriptions-view__icon-5',
                                        fill: 'none',
                                        viewBox: '0 0 24 24',
                                        stroke: 'currentColor',
                                        strokeWidth: '2',
                                      })}
                                    >
                                      {
                                        <path
                                          data-s-7e332c212=""
                                          strokeLinecap="round"
                                          strokeLinejoin="round"
                                          d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"
                                        />
                                      }
                                    </svg>
                                  }
                                  {<span data-s-7e332c212="">{ui.text($.formatDailyUsageWindow(row))}</span>}
                                </div>
                              ) : null}
                            </div>
                          ) : null}
                          {row.reset_cards ? (
                            <div data-s-7e332c212="" className="reset-card-summary">
                              {
                                <span data-s-7e332c212="">
                                  {ui.text(
                                    $.t('admin.subscriptions.resetCardsAvailable', {
                                      count: row.reset_cards.available_count,
                                    }),
                                  )}
                                </span>
                              }
                              {
                                <span data-s-7e332c212="">
                                  {ui.text(
                                    $.t('admin.subscriptions.resetCardsExpired', {
                                      count: row.reset_cards.expired_count,
                                    }),
                                  )}
                                </span>
                              }
                              {row.reset_cards.next_expiry_at ? (
                                <span data-s-7e332c212="">
                                  {ui.text(
                                    $.t('admin.subscriptions.resetCardsNextExpiry', {
                                      time: $.formatDateTimeToMinute(row.reset_cards.next_expiry_at),
                                    }),
                                  )}
                                </span>
                              ) : null}
                            </div>
                          ) : null}
                          {$.subscriptionLimitPoints(row, 'weekly') ? (
                            <div data-s-7e332c212="" className="usage-row">
                              {
                                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-14">
                                  {
                                    <span data-s-7e332c212="" className="usage-label">
                                      {ui.text($.t('admin.subscriptions.weekly'))}
                                    </span>
                                  }
                                  {
                                    <div
                                      data-s-7e332c212=""
                                      className="views-admin-subscriptions-view__panel-17"
                                    >
                                      {
                                        <div
                                          {...ui.dom({
                                            'data-s-7e332c212': '',
                                            className: [
                                              'views-admin-subscriptions-view__panel-18',
                                              $.getProgressClass(
                                                $.subscriptionUsagePoints(row, 'weekly'),
                                                $.subscriptionLimitPoints(row, 'weekly'),
                                              ),
                                            ],
                                            style: {
                                              width: $.getProgressWidth(
                                                $.subscriptionUsagePoints(row, 'weekly'),
                                                $.subscriptionLimitPoints(row, 'weekly'),
                                              ),
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <span data-s-7e332c212="" className="usage-amount">
                                      {ui.text(
                                        $.formatPointRange(
                                          $.subscriptionUsagePoints(row, 'weekly'),
                                          $.subscriptionLimitPoints(row, 'weekly'),
                                        ),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                              {row.weekly_window_start ? (
                                <div data-s-7e332c212="" className="reset-info">
                                  {
                                    <svg
                                      {...ui.dom({
                                        'data-s-7e332c212': '',
                                        className: 'views-admin-subscriptions-view__icon-5',
                                        fill: 'none',
                                        viewBox: '0 0 24 24',
                                        stroke: 'currentColor',
                                        strokeWidth: '2',
                                      })}
                                    >
                                      {
                                        <path
                                          data-s-7e332c212=""
                                          strokeLinecap="round"
                                          strokeLinejoin="round"
                                          d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"
                                        />
                                      }
                                    </svg>
                                  }
                                  {
                                    <span data-s-7e332c212="">
                                      {ui.text($.formatResetTime(row.weekly_window_start, 'weekly'))}
                                    </span>
                                  }
                                </div>
                              ) : null}
                            </div>
                          ) : null}
                          {$.subscriptionLimitPoints(row, 'monthly') ? (
                            <div data-s-7e332c212="" className="usage-row">
                              {
                                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-14">
                                  {
                                    <span data-s-7e332c212="" className="usage-label">
                                      {ui.text($.t('admin.subscriptions.monthly'))}
                                    </span>
                                  }
                                  {
                                    <div
                                      data-s-7e332c212=""
                                      className="views-admin-subscriptions-view__panel-17"
                                    >
                                      {
                                        <div
                                          {...ui.dom({
                                            'data-s-7e332c212': '',
                                            className: [
                                              'views-admin-subscriptions-view__panel-18',
                                              $.getProgressClass(
                                                $.subscriptionUsagePoints(row, 'monthly'),
                                                $.subscriptionLimitPoints(row, 'monthly'),
                                              ),
                                            ],
                                            style: {
                                              width: $.getProgressWidth(
                                                $.subscriptionUsagePoints(row, 'monthly'),
                                                $.subscriptionLimitPoints(row, 'monthly'),
                                              ),
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <span data-s-7e332c212="" className="usage-amount">
                                      {ui.text(
                                        $.formatPointRange(
                                          $.subscriptionUsagePoints(row, 'monthly'),
                                          $.subscriptionLimitPoints(row, 'monthly'),
                                        ),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                              {row.monthly_window_start ? (
                                <div data-s-7e332c212="" className="reset-info">
                                  {
                                    <svg
                                      {...ui.dom({
                                        'data-s-7e332c212': '',
                                        className: 'views-admin-subscriptions-view__icon-5',
                                        fill: 'none',
                                        viewBox: '0 0 24 24',
                                        stroke: 'currentColor',
                                        strokeWidth: '2',
                                      })}
                                    >
                                      {
                                        <path
                                          data-s-7e332c212=""
                                          strokeLinecap="round"
                                          strokeLinejoin="round"
                                          d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"
                                        />
                                      }
                                    </svg>
                                  }
                                  {
                                    <span data-s-7e332c212="">
                                      {ui.text($.formatResetTime(row.monthly_window_start, 'monthly'))}
                                    </span>
                                  }
                                </div>
                              ) : null}
                            </div>
                          ) : null}
                          {!$.subscriptionLimitPoints(row, 'daily') &&
                          !$.subscriptionLimitPoints(row, 'weekly') &&
                          !$.subscriptionLimitPoints(row, 'monthly') ? (
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-19">
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-7">
                                  {'∞'}
                                </span>
                              }
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-8">
                                  {ui.text($.t('admin.subscriptions.unlimited'))}
                                </span>
                              }
                            </div>
                          ) : null}
                        </div>
                      ),
                      'cell-expires_at': ({ value }: any) =>
                        value ? (
                          <div data-s-7e332c212="">
                            {
                              <span
                                {...ui.dom({
                                  'data-s-7e332c212': '',
                                  className: [
                                    'views-admin-subscriptions-view__text-9',
                                    $.isExpiringSoon(value)
                                      ? 'views-admin-subscriptions-view__text-13'
                                      : 'views-admin-subscriptions-view__text-14',
                                  ],
                                })}
                              >
                                {ui.text($.formatDateTimeToMinute(value))}
                              </span>
                            }
                            {ui.list([$.formatRemainingExpiry(value)], (remainingExpiry) => (
                              <ui.Fragment key={remainingExpiry ?? 'expired'}>
                                {remainingExpiry ? (
                                  <div
                                    data-s-7e332c212=""
                                    className="views-admin-subscriptions-view__panel-20"
                                  >
                                    {ui.text(remainingExpiry)}
                                  </div>
                                ) : null}
                              </ui.Fragment>
                            ))}
                          </div>
                        ) : (
                          <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-10">
                            {ui.text($.t('admin.subscriptions.noExpiration'))}
                          </span>
                        ),
                      'cell-status': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            'data-s-7e332c212': '',
                            className: [
                              'badge',
                              value === 'active'
                                ? 'badge-success'
                                : value === 'expired'
                                  ? 'badge-warning'
                                  : 'badge-danger',
                            ],
                          })}
                        >
                          {ui.text($.t(`admin.subscriptions.status.${value}`))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-21">
                          {row.status === 'active' || row.status === 'expired' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-7e332c212': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleExtend(row)
                                },
                                className: 'views-admin-subscriptions-view__action-5',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-7e332c212': '', name: 'calendar', size: 'sm' })}
                                />
                              }
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-11">
                                  {ui.text($.t('admin.subscriptions.adjust'))}
                                </span>
                              }
                            </LiquidButton>
                          ) : null}
                          {row.status === 'active' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-7e332c212': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleResetQuota(row)
                                },
                                disabled: $.resettingQuota && $.resettingSubscription?.id === row.id,
                                className: 'views-admin-subscriptions-view__action-6',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-7e332c212': '', name: 'refresh', size: 'sm' })}
                                />
                              }
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-11">
                                  {ui.text($.t('admin.subscriptions.resetWeekly'))}
                                </span>
                              }
                            </LiquidButton>
                          ) : null}
                          {row.status === 'active' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-7e332c212': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleRevoke(row)
                                },
                                className: 'views-admin-subscriptions-view__action-7',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-7e332c212': '', name: 'ban', size: 'sm' })} />}
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-11">
                                  {ui.text($.t('admin.subscriptions.revoke'))}
                                </span>
                              }
                            </LiquidButton>
                          ) : null}
                          {row.status === 'revoked' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-7e332c212': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleRestore(row)
                                },
                                className: 'views-admin-subscriptions-view__action-8',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-7e332c212': '', name: 'refresh', size: 'sm' })}
                                />
                              }
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-11">
                                  {ui.text($.t('admin.subscriptions.restore'))}
                                </span>
                              }
                            </LiquidButton>
                          ) : null}
                        </div>
                      ),
                      empty: () => (
                        <EmptyState
                          {...ui.props({
                            'data-s-7e332c212': '',
                            title: $.t('admin.subscriptions.noSubscriptionsYet'),
                            description: $.t('admin.subscriptions.assignFirstSubscription'),
                            actionText: $.t('admin.subscriptions.assignSubscription'),
                            onAction: () => {
                              $.showAssignModal = true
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
                      'data-s-7e332c212': '',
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
      {$.bulkAction !== null ? (
        <BulkSubscriptionActionDialog
          {...ui.props({
            'data-s-7e332c212': '',
            show: true,
            action: $.bulkAction,
            subscriptions: $.bulkSubscriptions,
            onClose: () => {
              $.bulkAction = null
            },
            onCompleted: $.handleBulkCompleted,
          })}
        />
      ) : null}
      {$.pendingSubscriptions.length > 0 ? (
        <section data-s-7e332c212="" className="admin-pending-list card">
          {
            <div data-s-7e332c212="" className="admin-pending-list__header">
              {
                <div data-s-7e332c212="">
                  {<h2 data-s-7e332c212="">{ui.text($.t('admin.subscriptions.pendingSubscriptions'))}</h2>}
                  {<p data-s-7e332c212="">{ui.text($.t('admin.subscriptions.pendingSubscriptionsDesc'))}</p>}
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-7e332c212': '',
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: 'btn btn-secondary btn-sm',
                    disabled: $.pendingLoading,
                    onClick: $.loadPendingSubscriptions,
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-7e332c212': '', name: 'refresh', size: 'sm' })} />}{' '}
                  {ui.text($.t('common.refresh'))}
                </LiquidButton>
              }
            </div>
          }
          {
            <div data-s-7e332c212="" className="admin-pending-list__items">
              {ui.list($.pendingSubscriptions, (pending) => (
                <article key={pending.id} data-s-7e332c212="" className="admin-pending-item">
                  {
                    <div data-s-7e332c212="">
                      {
                        <strong data-s-7e332c212="">
                          {ui.text(pending.group?.name || `Group #${pending.group_id}`)}
                        </strong>
                      }
                      {
                        <span data-s-7e332c212="" className="badge badge-warning">
                          {ui.text(pending.platform)}
                        </span>
                      }
                    </div>
                  }
                  {
                    <dl data-s-7e332c212="">
                      {
                        <div data-s-7e332c212="">
                          {<dt data-s-7e332c212="">{ui.text($.t('admin.subscriptions.form.user'))}</dt>}
                          {
                            <dd data-s-7e332c212="">
                              {'#'}
                              {ui.text(pending.user_id)}
                            </dd>
                          }
                        </div>
                      }
                      {
                        <div data-s-7e332c212="">
                          {<dt data-s-7e332c212="">{ui.text($.t('admin.subscriptions.pendingSource'))}</dt>}
                          {<dd data-s-7e332c212="">{ui.text(pending.source_type)}</dd>}
                        </div>
                      }
                      {
                        <div data-s-7e332c212="">
                          {
                            <dt data-s-7e332c212="">
                              {ui.text($.t('admin.subscriptions.expectedActivation'))}
                            </dt>
                          }
                          {
                            <dd data-s-7e332c212="">
                              {ui.text(
                                pending.expected_activation_at
                                  ? $.formatDateTimeToMinute(pending.expected_activation_at)
                                  : $.t('common.unknown'),
                              )}
                            </dd>
                          }
                        </div>
                      }
                    </dl>
                  }
                </article>
              ))}
            </div>
          }
        </section>
      ) : null}
      {
        <BaseDialog
          {...ui.props({
            'data-s-7e332c212': '',
            show: $.showAssignModal,
            title: $.t('admin.subscriptions.assignSubscription'),
            width: 'normal',
            showCloseButton: !$.submitting,
            closeOnEscape: !$.submitting,
            onClose: $.closeAssignModal,
            slots: {
              footer: () => (
                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-22">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-7e332c212': '',
                        variant: 'outline',
                        onClick: $.closeAssignModal,
                        type: 'button',
                        disabled: $.submitting,
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.batchAssignResult ? $.t('common.close') : $.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-7e332c212': '',
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'assign-subscription-form',
                        disabled: $.submitting || ($.batchAssignEnabled && $.assignUsers.length === 0),
                        className: 'btn btn-primary',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-7e332c212': '',
                            loading: $.submitting,
                            loadingText: $.t('admin.subscriptions.assigning'),
                          })}
                        >
                          {ui.text($.t('admin.subscriptions.assign'))}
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
                'data-s-7e332c212': '',
                id: 'assign-subscription-form',
                onSubmit: ui.event(['prevent'], $.handleAssignSubscription),
                className: 'views-admin-subscriptions-view__form',
              })}
            >
              {
                <label
                  data-s-7e332c212=""
                  className="flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300"
                >
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-7e332c212': '',
                          type: 'checkbox',
                          disabled: $.submitting,
                          onNativeChange: $.resetAssignUsers,
                        },
                        ui.control(
                          'input',
                          'checkbox',
                          $.batchAssignEnabled,
                          ($next: any) => {
                            $.batchAssignEnabled = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }{' '}
                  {ui.text($.t('admin.subscriptions.batchAssign.enable'))}
                </label>
              }
              {$.batchAssignEnabled ? (
                <p data-s-7e332c212="" className="input-hint">
                  {ui.text($.t('admin.subscriptions.batchAssign.hint'))}
                </p>
              ) : null}
              {
                <div data-s-7e332c212="">
                  {
                    <label data-s-7e332c212="" className="input-label">
                      {ui.text($.t('admin.subscriptions.form.user'))}
                    </label>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-7e332c212': '',
                        className: 'views-admin-subscriptions-view__panel-9',
                        'data-assign-user-search': true,
                      })}
                    >
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-7e332c212': '',
                              type: 'text',
                              disabled: $.submitting || ($.batchAssignEnabled && $.assignUsers.length >= 100),
                              className: 'views-admin-subscriptions-view__field-2 input',
                              placeholder: $.t('admin.usage.searchUserPlaceholder'),
                              onInput: $.debounceSearchUsers,
                              onFocus: () => {
                                $.showUserDropdown = true
                              },
                            },
                            ui.control(
                              'input',
                              'text',
                              $.userSearchKeyword,
                              ($next: any) => {
                                $.userSearchKeyword = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {$.selectedUser ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-7e332c212': '',
                            variant: 'ghost',
                            onClick: $.clearUserSelection,
                            type: 'button',
                            className: 'views-admin-subscriptions-view__action',
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({ 'data-s-7e332c212': '', name: 'x', size: 'sm', strokeWidth: 2 })}
                            />
                          }
                        </LiquidButton>
                      ) : null}
                      {$.showUserDropdown && ($.userSearchResults.length > 0 || $.userSearchKeyword) ? (
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-4">
                          {$.userSearchLoading ? (
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-5">
                              {ui.text($.t('common.loading'))}
                            </div>
                          ) : $.userSearchResults.length === 0 && $.userSearchKeyword ? (
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-5">
                              {ui.text($.t('common.noOptionsFound'))}
                            </div>
                          ) : null}
                          {ui.list($.userSearchResults, (user) => (
                            <LiquidButton
                              key={user.id}
                              {...ui.props({
                                'data-s-7e332c212': '',
                                variant: 'ghost',
                                type: 'button',
                                disabled:
                                  $.submitting ||
                                  ($.batchAssignEnabled &&
                                    $.assignUsers.some((selected) => selected.id === user.id)),
                                onClick: () => {
                                  $.selectUser(user)
                                },
                                className: 'views-admin-subscriptions-view__action-2 disabled:opacity-50',
                              })}
                            >
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text">
                                  {ui.text(user.email)}
                                </span>
                              }
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-2">
                                  {'#'}
                                  {ui.text(user.id)}
                                </span>
                              }
                            </LiquidButton>
                          ))}
                        </div>
                      ) : null}
                    </div>
                  }
                  {$.batchAssignEnabled && $.assignUsers.length > 0 ? (
                    <div data-s-7e332c212="" className="mt-2 space-y-2">
                      {
                        <p data-s-7e332c212="" className="text-sm text-gray-600 dark:text-gray-400">
                          {ui.text(
                            $.t('admin.subscriptions.batchAssign.selected', {
                              count: $.assignUsers.length,
                            }),
                          )}
                        </p>
                      }
                      {
                        <ul data-s-7e332c212="" className="max-h-40 space-y-1 overflow-y-auto">
                          {ui.list($.assignUsers, (user) => (
                            <li
                              key={user.id}
                              data-s-7e332c212=""
                              className="flex items-center justify-between gap-2 rounded-lg bg-gray-50 px-3 py-1 text-sm dark:bg-dark-700"
                            >
                              {
                                <span data-s-7e332c212="" className="truncate">
                                  {ui.text(user.email)}{' '}
                                  {
                                    <span data-s-7e332c212="" className="text-gray-500">
                                      {'#'}
                                      {ui.text(user.id)}
                                    </span>
                                  }
                                </span>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-7e332c212': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    disabled: $.submitting,
                                    'aria-label': $.t('admin.subscriptions.batchAssign.removeUser', {
                                      email: user.email,
                                    }),
                                    onClick: () => {
                                      $.assignUsers = $.assignUsers.filter(
                                        (selected) => selected.id !== user.id,
                                      )
                                    },
                                  })}
                                >
                                  {<Icon {...ui.props({ 'data-s-7e332c212': '', name: 'x', size: 'sm' })} />}
                                </LiquidButton>
                              }
                            </li>
                          ))}
                        </ul>
                      }
                    </div>
                  ) : null}
                </div>
              }
              {
                <div data-s-7e332c212="">
                  {
                    <label data-s-7e332c212="" className="input-label">
                      {ui.text($.t('admin.subscriptions.form.group'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-7e332c212': '',
                        disabled: $.submitting,
                        options: $.subscriptionGroupOptions,
                        placeholder: $.t('admin.subscriptions.selectGroup'),
                        modelValue: $.assignForm.group_id,
                        onUpdateModelValue: ($next: any) => {
                          $.assignForm.group_id = $next
                        },
                        slots: {
                          selected: ({ option }: any) =>
                            option ? (
                              <GroupBadge
                                {...ui.props({
                                  'data-s-7e332c212': '',
                                  name: (option as unknown as GroupOption).label,
                                  platform: (option as unknown as GroupOption).platform,
                                  subscriptionType: (option as unknown as GroupOption).subscriptionType,
                                  rateMultiplier: (option as unknown as GroupOption).rate,
                                })}
                              />
                            ) : (
                              <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-6">
                                {ui.text($.t('admin.subscriptions.selectGroup'))}
                              </span>
                            ),
                          option: ({ option, selected }: any) => (
                            <GroupOptionItem
                              {...ui.props({
                                'data-s-7e332c212': '',
                                name: (option as unknown as GroupOption).label,
                                platform: (option as unknown as GroupOption).platform,
                                subscriptionType: (option as unknown as GroupOption).subscriptionType,
                                rateMultiplier: (option as unknown as GroupOption).rate,
                                description: (option as unknown as GroupOption).description,
                                selected: selected,
                              })}
                            />
                          ),
                        },
                      })}
                    />
                  }
                  {
                    <p data-s-7e332c212="" className="input-hint">
                      {ui.text($.t('admin.subscriptions.groupHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-7e332c212="">
                  {
                    <label data-s-7e332c212="" className="input-label">
                      {ui.text($.t('admin.subscriptions.form.validityDays'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-7e332c212': '',
                          type: 'number',
                          min: '1',
                          max: '36500',
                          step: '1',
                          disabled: $.submitting,
                          className: 'input',
                        },
                        ui.control(
                          'input',
                          'number',
                          $.assignForm.validity_days,
                          ($next: any) => {
                            $.assignForm.validity_days = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p data-s-7e332c212="" className="input-hint">
                      {ui.text($.t('admin.subscriptions.validityHint'))}
                    </p>
                  }
                </div>
              }
              {$.batchAssignResult ? (
                <div data-s-7e332c212="" className="space-y-2 text-sm" role="status">
                  {
                    <p data-s-7e332c212="">
                      {ui.text(
                        $.t('admin.subscriptions.batchAssign.result', {
                          success: $.batchAssignResult.success_count,
                          failed: $.batchAssignResult.failed_count,
                        }),
                      )}
                    </p>
                  }
                  {$.batchAssignResult.errors.length ? (
                    <ul
                      data-s-7e332c212=""
                      className="max-h-40 space-y-1 overflow-y-auto text-red-600 dark:text-red-400"
                    >
                      {ui.list($.batchAssignResult.errors, (error, index) => (
                        <li key={index} data-s-7e332c212="">
                          {ui.text(error)}
                        </li>
                      ))}
                    </ul>
                  ) : null}
                  {$.batchAssignResult.failed_count > 0 ? (
                    <p data-s-7e332c212="" className="input-hint">
                      {ui.text($.t('admin.subscriptions.batchAssign.retryHint'))}
                    </p>
                  ) : null}
                </div>
              ) : null}
            </form>
          }
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-7e332c212': '',
            show: $.showIssueCardsModal,
            title: $.t('admin.subscriptions.issueResetCards'),
            width: 'narrow',
            onClose: $.closeIssueCardsModal,
            slots: {
              footer: () => (
                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-22">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-7e332c212': '',
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        onClick: $.closeIssueCardsModal,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-7e332c212': '',
                        type: 'submit',
                        form: 'issue-reset-cards-form',
                        className: 'btn btn-primary',
                        disabled: $.issuingCards,
                      })}
                    >
                      {ui.text(
                        $.issuingCards ? $.t('common.saving') : $.t('admin.subscriptions.issueResetCards'),
                      )}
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
                'data-s-7e332c212': '',
                id: 'issue-reset-cards-form',
                className: 'views-admin-subscriptions-view__form',
                onSubmit: ui.event(['prevent'], $.issueResetCards),
              })}
            >
              {
                <p data-s-7e332c212="" className="views-admin-subscriptions-view__description">
                  {ui.text(
                    $.t('admin.subscriptions.issueResetCardsSelected', {
                      count: $.selectedCount,
                    }),
                  )}
                </p>
              }
              {
                <div data-s-7e332c212="">
                  {
                    <label data-s-7e332c212="" className="input-label">
                      {ui.text($.t('admin.subscriptions.resetCardQuantity'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-7e332c212': '',
                          type: 'number',
                          min: '1',
                          max: '1000',
                          step: '1',
                          className: 'input',
                          required: true,
                        },
                        ui.control(
                          'input',
                          'number',
                          $.issueCardsForm.quantity,
                          ($next: any) => {
                            $.issueCardsForm.quantity = $next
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
                <div data-s-7e332c212="">
                  {
                    <label data-s-7e332c212="" className="input-label">
                      {ui.text($.t('admin.subscriptions.resetCardValidityDays'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-7e332c212': '',
                          type: 'number',
                          min: '1',
                          max: '3650',
                          step: '1',
                          className: 'input',
                          required: true,
                        },
                        ui.control(
                          'input',
                          'number',
                          $.issueCardsForm.validity_days,
                          ($next: any) => {
                            $.issueCardsForm.validity_days = $next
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
                <p data-s-7e332c212="" className="input-hint">
                  {ui.text(
                    $.t('admin.subscriptions.issueResetCardsTotal', {
                      count: $.selectedCount * $.issueCardsForm.quantity,
                    }),
                  )}
                </p>
              }
            </form>
          }
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-7e332c212': '',
            show: $.showExtendModal,
            title: $.t('admin.subscriptions.adjustSubscription'),
            width: 'narrow',
            onClose: $.closeExtendModal,
            slots: {
              footer: () =>
                $.extendingSubscription ? (
                  <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-22">
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-7e332c212': '',
                          variant: 'outline',
                          onClick: $.closeExtendModal,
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
                          'data-s-7e332c212': '',
                          type: 'submit',
                          form: 'extend-subscription-form',
                          disabled: $.submitting,
                          className: 'btn btn-primary',
                        })}
                      >
                        {ui.text(
                          $.submitting
                            ? $.t('admin.subscriptions.adjusting')
                            : $.t('admin.subscriptions.adjust'),
                        )}
                      </button>
                    }
                  </div>
                ) : null,
            },
          })}
        >
          {$.extendingSubscription ? (
            <form
              {...ui.dom({
                'data-s-7e332c212': '',
                id: 'extend-subscription-form',
                onSubmit: ui.event(['prevent'], $.handleExtendSubscription),
                className: 'views-admin-subscriptions-view__form',
              })}
            >
              {
                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-23">
                  {
                    <p data-s-7e332c212="" className="views-admin-subscriptions-view__description">
                      {ui.text($.t('admin.subscriptions.adjustingFor'))}{' '}
                      {
                        <span data-s-7e332c212="" className="views-admin-subscriptions-view__text">
                          {ui.text($.extendingSubscription.user?.email)}
                        </span>
                      }
                    </p>
                  }
                  {
                    <p data-s-7e332c212="" className="views-admin-subscriptions-view__description-2">
                      {ui.text($.t('admin.subscriptions.currentExpiration'))}
                      {': '}
                      {
                        <span data-s-7e332c212="" className="views-admin-subscriptions-view__text">
                          {ui.text(
                            $.extendingSubscription.expires_at
                              ? $.formatDateTimeToMinute($.extendingSubscription.expires_at)
                              : $.t('admin.subscriptions.noExpiration'),
                          )}
                        </span>
                      }
                    </p>
                  }
                  {$.extendingSubscription.expires_at ? (
                    <p data-s-7e332c212="" className="views-admin-subscriptions-view__description-2">
                      {ui.text($.t('admin.subscriptions.remainingDays'))}
                      {': '}
                      {
                        <span data-s-7e332c212="" className="views-admin-subscriptions-view__text">
                          {ui.text($.getDaysRemaining($.extendingSubscription.expires_at) ?? 0)}
                        </span>
                      }
                    </p>
                  ) : null}
                </div>
              }
              {
                <div data-s-7e332c212="">
                  {
                    <label data-s-7e332c212="" className="input-label">
                      {ui.text($.t('admin.subscriptions.form.adjustDays'))}
                    </label>
                  }
                  {
                    <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-14">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-7e332c212': '',
                              type: 'number',
                              required: true,
                              className: 'views-admin-subscriptions-view__field-3 input',
                              placeholder: $.t('admin.subscriptions.adjustDaysPlaceholder'),
                            },
                            ui.control(
                              'input',
                              'number',
                              $.extendForm.days,
                              ($next: any) => {
                                $.extendForm.days = $next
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
                    <p data-s-7e332c212="" className="input-hint">
                      {ui.text($.t('admin.subscriptions.adjustHint'))}
                    </p>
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
            'data-s-7e332c212': '',
            show: $.showRevokeDialog,
            title: $.t('admin.subscriptions.revokeSubscription'),
            message: $.t('admin.subscriptions.revokeConfirm', {
              user: $.revokingSubscription?.user?.email,
            }),
            confirmText: $.t('admin.subscriptions.revoke'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.confirmRevoke,
            onCancel: () => {
              $.showRevokeDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-7e332c212': '',
            show: $.showRestoreDialog,
            title: $.t('admin.subscriptions.restoreSubscription'),
            message: $.t('admin.subscriptions.restoreConfirm', {
              user: $.restoringSubscription?.user?.email,
            }),
            confirmText: $.t('admin.subscriptions.restore'),
            cancelText: $.t('common.cancel'),
            onConfirm: $.confirmRestore,
            onCancel: () => {
              $.showRestoreDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-7e332c212': '',
            show: $.showResetQuotaConfirm,
            title: $.t('admin.subscriptions.resetWeeklyTitle'),
            message: $.resetWeeklyConfirmMessage,
            confirmText: $.t('admin.subscriptions.resetWeekly'),
            cancelText: $.t('common.cancel'),
            onConfirm: $.confirmResetQuota,
            onCancel: () => {
              $.showResetQuotaConfirm = false
            },
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-7e332c212': '',
            show: $.operationResult !== null,
            title: $.operationResultTitle,
            width: 'normal',
            onClose: $.closeOperationResult,
            slots: {
              footer: () => (
                <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-22">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-7e332c212': '',
                        type: 'button',
                        className: 'btn btn-primary',
                        onClick: $.closeOperationResult,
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
          {
            <div data-s-7e332c212="" className="subscription-operation-result">
              {
                <div data-s-7e332c212="" className="subscription-operation-result__summary">
                  {ui.text($.operationResultSummary)}{' '}
                  {$.operationResult?.kind === 'issue' ? (
                    <span data-s-7e332c212="">
                      {ui.text(
                        $.t('admin.subscriptions.operationResultTotalIssued', {
                          count: $.operationResult.total_issued,
                        }),
                      )}
                    </span>
                  ) : null}
                </div>
              }
              {ui.list($.operationResult?.items || [], (item) => (
                <div
                  key={`${item.subscription_id}-${item.success ? 'ok' : 'error'}`}
                  data-s-7e332c212=""
                  className="subscription-operation-result__item"
                >
                  {
                    <div data-s-7e332c212="" className="subscription-operation-result__item-header">
                      {
                        <span data-s-7e332c212="" className="subscription-operation-result__label">
                          {ui.text(item.label)}
                        </span>
                      }
                      {
                        <span
                          {...ui.dom({
                            'data-s-7e332c212': '',
                            className: ['badge', item.success ? 'badge-success' : 'badge-danger'],
                          })}
                        >
                          {ui.text(
                            item.success
                              ? $.t('admin.subscriptions.operationResultSuccess')
                              : $.t('admin.subscriptions.operationResultFailed'),
                          )}
                        </span>
                      }
                    </div>
                  }
                  {item.detail ? (
                    <p data-s-7e332c212="" className="subscription-operation-result__detail">
                      {ui.text(item.detail)}
                    </p>
                  ) : null}
                  {item.error ? (
                    <p data-s-7e332c212="" className="subscription-operation-result__error">
                      {ui.text(
                        $.t('admin.subscriptions.operationResultError', {
                          reason: item.error,
                        }),
                      )}
                    </p>
                  ) : null}
                </div>
              ))}
              {$.operationResult && $.operationResult.items.length === 0 ? (
                <p data-s-7e332c212="" className="input-hint">
                  {ui.text($.t('common.noData'))}
                </p>
              ) : null}
            </div>
          }
        </BaseDialog>
      }
      {
        <ui.Portal {...ui.props({ 'data-s-7e332c212': '', to: 'body' })}>
          {
            <ui.Transition {...ui.props({ 'data-s-7e332c212': '', name: 'modal' })}>
              {$.showGuideModal ? (
                <div
                  {...ui.dom({
                    'data-s-7e332c212': '',
                    className: 'views-admin-subscriptions-view__panel-24',
                    onMouseDown: ui.event(['self'], () => {
                      $.showGuideModal = false
                    }),
                  })}
                >
                  {
                    <div
                      {...ui.dom({
                        'data-s-7e332c212': '',
                        className: 'views-admin-subscriptions-view__panel-25',
                        onClick: () => {
                          $.showGuideModal = false
                        },
                      })}
                    />
                  }
                  {
                    <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-26 card-body">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-7e332c212': '',
                            variant: 'ghost',
                            type: 'button',
                            className: 'views-admin-subscriptions-view__action-9',
                            onClick: () => {
                              $.showGuideModal = false
                            },
                          })}
                        >
                          {
                            <svg
                              {...ui.dom({
                                'data-s-7e332c212': '',
                                className: 'views-admin-subscriptions-view__icon-7',
                                fill: 'none',
                                viewBox: '0 0 24 24',
                                stroke: 'currentColor',
                                strokeWidth: '2',
                              })}
                            >
                              {
                                <path
                                  data-s-7e332c212=""
                                  strokeLinecap="round"
                                  strokeLinejoin="round"
                                  d="M6 18L18 6M6 6l12 12"
                                />
                              }
                            </svg>
                          }
                        </LiquidButton>
                      }
                      {
                        <h2 data-s-7e332c212="" className="views-admin-subscriptions-view__heading">
                          {ui.text($.t('admin.subscriptions.guide.title'))}
                        </h2>
                      }
                      {
                        <p data-s-7e332c212="" className="views-admin-subscriptions-view__description-3">
                          {ui.text($.t('admin.subscriptions.guide.subtitle'))}
                        </p>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-27">
                          {
                            <h3 data-s-7e332c212="" className="views-admin-subscriptions-view__heading-2">
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-12">
                                  {'1'}
                                </span>
                              }{' '}
                              {ui.text($.t('admin.subscriptions.guide.step1.title'))}
                            </h3>
                          }
                          {
                            <ol data-s-7e332c212="" className="views-admin-subscriptions-view__list">
                              {
                                <li data-s-7e332c212="">
                                  {ui.text($.t('admin.subscriptions.guide.step1.line1'))}
                                </li>
                              }
                              {
                                <li data-s-7e332c212="">
                                  {ui.text($.t('admin.subscriptions.guide.step1.line2'))}
                                </li>
                              }
                              {
                                <li data-s-7e332c212="">
                                  {ui.text($.t('admin.subscriptions.guide.step1.line3'))}
                                </li>
                              }
                            </ol>
                          }
                          {
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-28">
                              {
                                <RouterLink
                                  {...ui.props({
                                    'data-s-7e332c212': '',
                                    to: '/admin/groups',
                                    onClick: () => {
                                      $.showGuideModal = false
                                    },
                                    className: 'views-admin-subscriptions-view__router-link',
                                  })}
                                >
                                  {ui.text($.t('admin.subscriptions.guide.step1.link'))}{' '}
                                  {
                                    <Icon
                                      {...ui.props({
                                        'data-s-7e332c212': '',
                                        name: 'arrowRight',
                                        size: 'xs',
                                      })}
                                    />
                                  }
                                </RouterLink>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-27">
                          {
                            <h3 data-s-7e332c212="" className="views-admin-subscriptions-view__heading-2">
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-12">
                                  {'2'}
                                </span>
                              }{' '}
                              {ui.text($.t('admin.subscriptions.guide.step2.title'))}
                            </h3>
                          }
                          {
                            <ol data-s-7e332c212="" className="views-admin-subscriptions-view__list">
                              {
                                <li data-s-7e332c212="">
                                  {ui.text($.t('admin.subscriptions.guide.step2.line1'))}
                                </li>
                              }
                              {
                                <li data-s-7e332c212="">
                                  {ui.text($.t('admin.subscriptions.guide.step2.line2'))}
                                </li>
                              }
                              {
                                <li data-s-7e332c212="">
                                  {ui.text($.t('admin.subscriptions.guide.step2.line3'))}
                                </li>
                              }
                            </ol>
                          }
                        </div>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-27">
                          {
                            <h3 data-s-7e332c212="" className="views-admin-subscriptions-view__heading-2">
                              {
                                <span data-s-7e332c212="" className="views-admin-subscriptions-view__text-12">
                                  {'3'}
                                </span>
                              }{' '}
                              {ui.text($.t('admin.subscriptions.guide.step3.title'))}
                            </h3>
                          }
                          {
                            <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-29">
                              {
                                <table data-s-7e332c212="" className="views-admin-subscriptions-view__table">
                                  {
                                    <tbody data-s-7e332c212="">
                                      {ui.list($.guideActionRows, (row, i) => (
                                        <tr
                                          key={i}
                                          data-s-7e332c212=""
                                          className="views-admin-subscriptions-view__row"
                                        >
                                          {
                                            <td
                                              data-s-7e332c212=""
                                              className="views-admin-subscriptions-view__cell"
                                            >
                                              {ui.text(row.action)}
                                            </td>
                                          }
                                          {
                                            <td
                                              data-s-7e332c212=""
                                              className="views-admin-subscriptions-view__cell-2"
                                            >
                                              {ui.text(row.desc)}
                                            </td>
                                          }
                                        </tr>
                                      ))}
                                    </tbody>
                                  }
                                </table>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-30">
                          {ui.text($.t('admin.subscriptions.guide.tip'))}
                        </div>
                      }
                      {
                        <div data-s-7e332c212="" className="views-admin-subscriptions-view__panel-31">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-7e332c212': '',
                                size: 'sm',
                                type: 'button',
                                className: 'btn btn-primary btn-sm',
                                onClick: () => {
                                  $.showGuideModal = false
                                },
                              })}
                            >
                              {ui.text($.t('common.close'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
            </ui.Transition>
          }
        </ui.Portal>
      }
    </AppLayout>
  )
})
