import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import DateTimePicker from '@/components/common/DateTimePicker'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useClipboard } from '@/composables/useClipboard'
import { useTableSelection } from '@/composables/useTableSelection'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { adminAPI } from '@/api/admin'
import { formatDateTime, formatPoints, getBrowserTimeZone, parseDateTimeLocalInput } from '@/utils/format'
import type {
  RedeemCode,
  RedeemCodeType,
  Group,
  GroupPlatform,
  SubscriptionType,
  BatchUpdateRedeemCodeFields,
} from '@/types'
import type { Column } from '@/components/common/types'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Select from '@/components/common/Select'
import GroupBadge from '@/components/common/GroupBadge'
import GroupOptionItem from '@/components/common/GroupOptionItem'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view('RedeemView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const { copyToClipboard: clipboardCopy } = useClipboard()
  const browserTimeZone = getBrowserTimeZone()

  interface GroupOption {
    value: number
    label: string
    description: string | null
    platform: GroupPlatform
    subscriptionType: SubscriptionType
    rate: number
  }

  const showGenerateDialog = ref(false)
  const showResultDialog = ref(false)
  const generatedCodes = ref<RedeemCode[]>([])
  const subscriptionGroups = ref<Group[]>([])

  // 订阅类型分组选项
  const subscriptionGroupOptions = computed(() => {
    return subscriptionGroups.value
      .filter((g) => g.subscription_type === 'subscription')
      .map((g) => ({
        value: g.id,
        label: g.name,
        description: g.description,
        platform: g.platform,
        subscriptionType: g.subscription_type,
        rate: g.rate_multiplier,
      }))
  })

  const batchGroupOptions = computed(() => [
    { value: null, label: t('admin.redeem.clearGroup') },
    ...subscriptionGroupOptions.value,
  ])

  const generatedCodesText = computed(() => {
    return generatedCodes.value.map((code) => code.code).join('\n')
  })

  const textareaHeight = computed(() => {
    const lineCount = generatedCodes.value.length
    const lineHeight = 24 // approximate line height in px
    const padding = 24 // top + bottom padding
    const minHeight = 60
    const maxHeight = 240
    const calculatedHeight = Math.min(Math.max(lineCount * lineHeight + padding, minHeight), maxHeight)
    return `${calculatedHeight}px`
  })

  const copiedAll = ref(false)

  const closeResultDialog = () => {
    showResultDialog.value = false
    generatedCodes.value = []
    copiedAll.value = false
  }

  const copyGeneratedCodes = async () => {
    const success = await clipboardCopy(generatedCodesText.value, t('admin.redeem.copied'))
    if (success) {
      copiedAll.value = true
      setTimeout(() => {
        copiedAll.value = false
      }, 2000)
    }
  }

  const downloadGeneratedCodes = () => {
    const blob = new Blob([generatedCodesText.value], { type: 'text/plain' })
    const url = window.URL.createObjectURL(blob)
    const link = document.createElement('a')
    link.href = url
    link.download = `redeem-codes-${formatDateValue(new Date(), 'YYYY-MM-DD', undefined, 'UTC')}.txt`
    document.body.appendChild(link)
    link.click()
    document.body.removeChild(link)
    window.URL.revokeObjectURL(url)
  }

  const columns = computed<Column[]>(() => [
    { key: 'select', label: '' },
    { key: 'code', label: t('admin.redeem.columns.code') },
    { key: 'type', label: t('admin.redeem.columns.type'), sortable: true },
    { key: 'value', label: t('admin.redeem.columns.value'), sortable: true },
    { key: 'status', label: t('admin.redeem.columns.status'), sortable: true },
    { key: 'used_by', label: t('admin.redeem.columns.usedBy') },
    { key: 'used_at', label: t('admin.redeem.columns.usedAt'), sortable: true },
    { key: 'expires_at', label: t('admin.redeem.columns.expiresAt'), sortable: true },
    { key: 'actions', label: t('admin.redeem.columns.actions') },
  ])

  const typeOptions = computed(() => [
    { value: 'balance', label: t('admin.redeem.balance') },
    { value: 'concurrency', label: t('admin.redeem.concurrency') },
    { value: 'subscription', label: t('admin.redeem.subscription') },
  ])

  const filterTypeOptions = computed(() => [
    { value: '', label: t('admin.redeem.allTypes') },
    { value: 'balance', label: t('admin.redeem.balance') },
    { value: 'concurrency', label: t('admin.redeem.concurrency') },
    { value: 'subscription', label: t('admin.redeem.subscription') },
    { value: 'invitation', label: t('admin.redeem.invitation') },
  ])

  const filterStatusOptions = computed(() => [
    { value: '', label: t('admin.redeem.allStatus') },
    { value: 'unused', label: t('admin.redeem.unused') },
    { value: 'used', label: t('admin.redeem.used') },
    { value: 'expired', label: t('admin.redeem.status.expired') },
    { value: 'disabled', label: t('admin.redeem.status.disabled') },
  ])

  const batchStatusOptions = computed(() => [
    { value: 'unused', label: t('admin.redeem.status.unused') },
    { value: 'disabled', label: t('admin.redeem.status.disabled') },
  ])

  const batchExpiryModeOptions = computed(() => [
    { value: 'clear', label: t('admin.redeem.neverExpires') },
    { value: 'custom', label: t('admin.redeem.customExpiry') },
  ])

  const codes = ref<RedeemCode[]>([])
  const loading = ref(true)
  const generating = ref(false)
  const batchUpdating = ref(false)
  const searchQuery = ref('')
  const filters = reactive({
    type: '',
    status: '',
  })
  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
    pages: 0,
  })
  const sortState = reactive({
    sort_by: 'id',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  let abortController: AbortController | null = null

  const showDeleteDialog = ref(false)
  const showDeleteUnusedDialog = ref(false)
  const showBatchUpdateDialog = ref(false)
  const deletingCode = ref<RedeemCode | null>(null)
  const copiedCode = ref<string | null>(null)

  const {
    selectedSet: selectedCodeIds,
    selectedCount,
    allVisibleSelected,
    select,
    deselect,
    clear: clearSelectedCodes,
    toggleVisible,
  } = useTableSelection<RedeemCode>({
    rows: codes,
    getId: (code) => code.id,
  })

  const batchUpdateForm = reactive({
    update_status: false,
    status: 'disabled' as 'unused' | 'disabled',
    update_expires_at: false,
    expires_mode: 'clear' as 'clear' | 'custom',
    expires_at_local: '',
    update_notes: false,
    notes: '',
    update_group_id: false,
    group_id: null as string | null,
  })

  type RedeemCodeExpiryOption = 'never' | '1' | '3' | '7' | 'custom'

  const redeemCodeExpiryOptions = computed<{ value: RedeemCodeExpiryOption; label: string }[]>(() => [
    { value: 'never', label: t('admin.redeem.neverExpires') },
    { value: '1', label: t('admin.redeem.expiryPresetDays', { days: 1 }) },
    { value: '3', label: t('admin.redeem.expiryPresetDays', { days: 3 }) },
    { value: '7', label: t('admin.redeem.expiryPresetDays', { days: 7 }) },
    { value: 'custom', label: t('admin.redeem.customExpiry') },
  ])

  const generateForm = reactive({
    type: 'balance' as RedeemCodeType,
    value: 10,
    count: 1,
    group_id: null as string | null,
    validity_days: 30,
    bonus_validity_days: 90,
    expiry_option: 'never' as RedeemCodeExpiryOption,
    custom_expiry_days: 7,
  })

  const buildRedeemQueryFilters = () => ({
    type: (filters.type || undefined) as RedeemCodeType | undefined,
    status: (filters.status || undefined) as 'used' | 'expired' | 'unused' | 'disabled' | undefined,
    search: searchQuery.value || undefined,
    sort_by: sortState.sort_by,
    sort_order: sortState.sort_order,
  })

  const loadCodes = async () => {
    if (abortController) {
      abortController.abort()
    }
    const currentController = new AbortController()
    abortController = currentController
    loading.value = true
    try {
      const response = await adminAPI.redeem.list(
        pagination.page,
        pagination.page_size,
        buildRedeemQueryFilters(),
        {
          signal: currentController.signal,
        },
      )
      if (currentController.signal.aborted) {
        return
      }
      codes.value = response.items
      pagination.total = response.total
      pagination.pages = response.pages
    } catch (error: any) {
      if (
        currentController.signal.aborted ||
        error?.name === 'AbortError' ||
        error?.code === 'ERR_CANCELED'
      ) {
        return
      }
      appStore.showError(t('admin.redeem.failedToLoad'))
      console.error('Error loading redeem codes:', error)
    } finally {
      if (abortController === currentController && !currentController.signal.aborted) {
        loading.value = false
        abortController = null
      }
    }
  }

  let searchTimeout: ReturnType<typeof setTimeout>
  const handleSearch = () => {
    clearTimeout(searchTimeout)
    searchTimeout = setTimeout(() => {
      pagination.page = 1
      loadCodes()
    }, 300)
  }

  const handlePageChange = (page: number) => {
    pagination.page = page
    loadCodes()
  }

  const handlePageSizeChange = (pageSize: number) => {
    pagination.page_size = pageSize
    pagination.page = 1
    loadCodes()
  }

  const handleSort = (key: string, order: 'asc' | 'desc') => {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    loadCodes()
  }

  const toggleSelectRow = (id: string, event: Event) => {
    const target = event.target as HTMLInputElement
    if (target.checked) {
      select(id)
      return
    }
    deselect(id)
  }

  const toggleSelectAllVisible = (event: Event) => {
    const target = event.target as HTMLInputElement
    toggleVisible(target.checked)
  }

  const getRedeemCodeExpiresInDays = () => {
    if (generateForm.expiry_option === 'never') {
      return undefined
    }
    if (generateForm.expiry_option === 'custom') {
      if (!Number.isFinite(generateForm.custom_expiry_days) || generateForm.custom_expiry_days < 1) {
        return null
      }
      return Math.floor(generateForm.custom_expiry_days)
    }
    return Number(generateForm.expiry_option)
  }

  const toDatetimeLocalInputValue = (date: Date) => {
    return formatDateValue(date, 'YYYY-MM-DDTHH:mm')
  }

  const resetBatchUpdateForm = () => {
    batchUpdateForm.update_status = false
    batchUpdateForm.status = 'disabled'
    batchUpdateForm.update_expires_at = false
    batchUpdateForm.expires_mode = 'clear'
    batchUpdateForm.expires_at_local = toDatetimeLocalInputValue(new Date(Date.now() + 24 * 60 * 60 * 1000))
    batchUpdateForm.update_notes = false
    batchUpdateForm.notes = ''
    batchUpdateForm.update_group_id = false
    batchUpdateForm.group_id = null
  }

  const openBatchUpdateDialog = () => {
    if (selectedCount.value === 0) {
      appStore.showInfo(t('admin.redeem.selectCodesFirst'))
      return
    }
    resetBatchUpdateForm()
    showBatchUpdateDialog.value = true
  }

  const closeBatchUpdateDialog = () => {
    showBatchUpdateDialog.value = false
  }

  const buildBatchUpdateFields = (): BatchUpdateRedeemCodeFields | null => {
    const fields: BatchUpdateRedeemCodeFields = {}

    if (batchUpdateForm.update_status) {
      fields.status = batchUpdateForm.status
    }
    if (batchUpdateForm.update_expires_at) {
      if (batchUpdateForm.expires_mode === 'clear') {
        fields.expires_at = null
      } else {
        const expiresAt = parseDateTimeLocalInput(batchUpdateForm.expires_at_local)
        if (expiresAt === null) {
          appStore.showError(t('admin.redeem.expiryDateRequired'))
          return null
        }
        fields.expires_at = new Date(expiresAt * 1000).toISOString()
      }
    }
    if (batchUpdateForm.update_notes) {
      fields.notes = batchUpdateForm.notes
    }
    if (batchUpdateForm.update_group_id) {
      fields.group_id = batchUpdateForm.group_id
    }

    return Object.keys(fields).length > 0 ? fields : null
  }

  const handleGenerateCodes = async () => {
    // 订阅类型必须选择分组
    if (generateForm.type === 'subscription' && !generateForm.group_id) {
      appStore.showError(t('admin.redeem.groupRequired'))
      return
    }

    const expiresInDays = getRedeemCodeExpiresInDays()
    if (expiresInDays === null) {
      appStore.showError(t('admin.redeem.expiryDaysRequired'))
      return
    }

    generating.value = true
    try {
      const result = await adminAPI.redeem.generate(
        generateForm.count,
        generateForm.type,
        generateForm.value,
        generateForm.type === 'subscription' ? generateForm.group_id : undefined,
        generateForm.type === 'subscription' ? generateForm.validity_days : undefined,
        expiresInDays,
        generateForm.type === 'balance' ? generateForm.bonus_validity_days : undefined,
      )
      showGenerateDialog.value = false
      generatedCodes.value = result
      showResultDialog.value = true
      // 重置表单
      generateForm.group_id = null
      generateForm.validity_days = 30
      generateForm.bonus_validity_days = 90
      generateForm.expiry_option = 'never'
      generateForm.custom_expiry_days = 7
      loadCodes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.redeem.failedToGenerate'))
      console.error('Error generating codes:', error)
    } finally {
      generating.value = false
    }
  }

  const copyToClipboard = async (text: string) => {
    const success = await clipboardCopy(text, t('admin.redeem.copied'))
    if (success) {
      copiedCode.value = text
      setTimeout(() => {
        copiedCode.value = null
      }, 2000)
    }
  }

  const handleExportCodes = async () => {
    try {
      const blob = await adminAPI.redeem.exportCodes(buildRedeemQueryFilters())

      // Create download link
      const url = window.URL.createObjectURL(blob)
      const link = document.createElement('a')
      link.href = url
      link.download = `redeem-codes-${formatDateValue(new Date(), 'YYYY-MM-DD', undefined, 'UTC')}.csv`
      document.body.appendChild(link)
      link.click()
      document.body.removeChild(link)
      window.URL.revokeObjectURL(url)

      appStore.showSuccess(t('admin.redeem.codesExported'))
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.redeem.failedToExport'))
      console.error('Error exporting codes:', error)
    }
  }

  const handleDelete = (code: RedeemCode) => {
    deletingCode.value = code
    showDeleteDialog.value = true
  }

  const confirmDelete = async () => {
    if (!deletingCode.value) return

    try {
      await adminAPI.redeem.delete(deletingCode.value.id)
      appStore.showSuccess(t('admin.redeem.codeDeleted'))
      showDeleteDialog.value = false
      deletingCode.value = null
      loadCodes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.redeem.failedToDelete'))
      console.error('Error deleting code:', error)
    }
  }

  const confirmDeleteUnused = async () => {
    try {
      // Get all unused codes and delete them
      const unusedCodesResponse = await adminAPI.redeem.list(1, 1000, { status: 'unused' })
      const unusedCodeIds = unusedCodesResponse.items.map((code) => code.id)

      if (unusedCodeIds.length === 0) {
        appStore.showInfo(t('admin.redeem.noUnusedCodes'))
        showDeleteUnusedDialog.value = false
        return
      }

      const result = await adminAPI.redeem.batchDelete(unusedCodeIds)
      appStore.showSuccess(t('admin.redeem.codesDeleted', { count: result.deleted }))
      showDeleteUnusedDialog.value = false
      loadCodes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.redeem.failedToDeleteUnused'))
      console.error('Error deleting unused codes:', error)
    }
  }

  const handleBatchUpdate = async () => {
    const ids = Array.from(selectedCodeIds.value)
    if (ids.length === 0) {
      appStore.showInfo(t('admin.redeem.selectCodesFirst'))
      return
    }

    const hasSelectedFields =
      batchUpdateForm.update_status ||
      batchUpdateForm.update_expires_at ||
      batchUpdateForm.update_notes ||
      batchUpdateForm.update_group_id
    if (!hasSelectedFields) {
      appStore.showError(t('admin.redeem.noBatchFieldsSelected'))
      return
    }

    const fields = buildBatchUpdateFields()
    if (!fields) {
      return
    }

    batchUpdating.value = true
    try {
      const result = await adminAPI.redeem.batchUpdate(ids, fields)
      appStore.showSuccess(t('admin.redeem.batchUpdateSuccess', { count: result.updated }))
      showBatchUpdateDialog.value = false
      clearSelectedCodes()
      loadCodes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.redeem.failedToBatchUpdate'))
      console.error('Error batch updating codes:', error)
    } finally {
      batchUpdating.value = false
    }
  }

  // 加载订阅类型分组
  const loadSubscriptionGroups = async () => {
    try {
      const groups = await adminAPI.groups.getAll()
      subscriptionGroups.value = groups
    } catch (error) {
      console.error('Error loading subscription groups:', error)
    }
  }

  onMounted(() => {
    loadCodes()
    loadSubscriptionGroups()
  })

  onUnmounted(() => {
    clearTimeout(searchTimeout)
    abortController?.abort()
  })

  const $ = ui.bindings({
    loadCodes,
    loading,
    t,
    handleExportCodes,
    showGenerateDialog,
    handleSearch,
    searchQuery,
    filterTypeOptions,
    filters,
    filterStatusOptions,
    openBatchUpdateDialog,
    selectedCount,
    batchUpdating,
    columns,
    codes,
    handleSort,
    allVisibleSelected,
    toggleSelectAllVisible,
    selectedCodeIds,
    toggleSelectRow,
    copyToClipboard,
    copiedCode,
    formatPoints,
    formatDateTime,
    handleDelete,
    clearSelectedCodes,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    showDeleteUnusedDialog,
    showDeleteDialog,
    confirmDelete,
    confirmDeleteUnused,
    handleGenerateCodes,
    typeOptions,
    generateForm,
    subscriptionGroupOptions,
    redeemCodeExpiryOptions,
    generating,
    closeBatchUpdateDialog,
    handleBatchUpdate,
    batchUpdateForm,
    batchStatusOptions,
    batchExpiryModeOptions,
    browserTimeZone,
    batchGroupOptions,
    showBatchUpdateDialog,
    closeResultDialog,
    generatedCodes,
    generatedCodesText,
    textareaHeight,
    copyGeneratedCodes,
    copiedAll,
    downloadGeneratedCodes,
    showResultDialog,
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
                    onClick: $.loadCodes,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-admin-redeem-view__icon-4' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    onClick: $.handleExportCodes,
                    className: 'btn btn-secondary',
                  })}
                >
                  {ui.text($.t('admin.redeem.exportCsv'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    onClick: () => {
                      $.showGenerateDialog = true
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {ui.text($.t('admin.redeem.generateCodes'))}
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
            slots: {
              filters: () => (
                <div className="toolbar-surface toolbar-row">
                  {
                    <div className="toolbar-group toolbar-group--grow">
                      {
                        <div className="views-admin-redeem-view__panel-2">
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'text',
                                  placeholder: $.t('admin.redeem.searchCodes'),
                                  className: 'input',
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
                            options: $.filterTypeOptions,
                            className: 'views-admin-redeem-view__field',
                            onChange: $.loadCodes,
                            modelValue: $.filters.type,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.type = $next
                            },
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.filterStatusOptions,
                            className: 'views-admin-redeem-view__field',
                            onChange: $.loadCodes,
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
                    <div className="toolbar-group toolbar-group--end">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            'data-test': 'batch-update-open',
                            onClick: $.openBatchUpdateDialog,
                            disabled: $.selectedCount === 0 || $.batchUpdating,
                            className: 'btn btn-secondary',
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                name: 'edit',
                                size: 'md',
                                className: 'views-admin-redeem-view__icon',
                              })}
                            />
                          }{' '}
                          {ui.text($.t('admin.redeem.batchUpdate'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              ),
              table: () => (
                <DataTable
                  {...ui.props({
                    columns: $.columns,
                    data: $.codes,
                    loading: $.loading,
                    serverSideSort: true,
                    defaultSortKey: 'id',
                    defaultSortOrder: 'desc',
                    onSort: $.handleSort,
                    slots: {
                      'header-select': () => (
                        <input
                          {...ui.dom({
                            'data-test': 'select-all-codes',
                            type: 'checkbox',
                            className: 'views-admin-redeem-view__field-2',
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
                            'data-test': 'select-code',
                            type: 'checkbox',
                            className: 'views-admin-redeem-view__field-2',
                            checked: $.selectedCodeIds.has(row.id),
                            onClick: ui.event(['stop'], () => {}),
                            onNativeChange: ($event: any) => {
                              $.toggleSelectRow(row.id, $event)
                            },
                          })}
                        />
                      ),
                      'cell-code': ({ value }: any) => (
                        <div className="views-admin-redeem-view__panel-4">
                          {<code className="views-admin-redeem-view__code">{ui.text(value)}</code>}
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.copyToClipboard(value)
                                },
                                className: [
                                  'views-admin-redeem-view__action-5',
                                  $.copiedCode === value
                                    ? 'views-admin-redeem-view__action-6'
                                    : 'views-admin-redeem-view__action-7',
                                ],
                                title:
                                  $.copiedCode === value
                                    ? $.t('admin.redeem.copied')
                                    : $.t('keys.copyToClipboard'),
                              })}
                            >
                              {$.copiedCode !== value ? (
                                <Icon {...ui.props({ name: 'copy', size: 'sm', strokeWidth: 2 })} />
                              ) : (
                                <svg
                                  className="views-admin-redeem-view__icon-2"
                                  fill="none"
                                  stroke="currentColor"
                                  viewBox="0 0 24 24"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M5 13l4 4L19 7',
                                      })}
                                    />
                                  }
                                </svg>
                              )}
                            </LiquidButton>
                          }
                        </div>
                      ),
                      'cell-type': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            className: [
                              'badge',
                              value === 'balance'
                                ? 'badge-success'
                                : value === 'subscription'
                                  ? 'badge-warning'
                                  : 'badge-primary',
                            ],
                          })}
                        >
                          {ui.text($.t('admin.redeem.types.' + value))}
                        </span>
                      ),
                      'cell-value': ({ value, row }: any) => (
                        <span className="views-admin-redeem-view__text">
                          {row.type === 'balance' ? (
                            ui.text($.formatPoints(value))
                          ) : row.type === 'subscription' ? (
                            <>
                              {ui.text(row.validity_days || 30)} {ui.text($.t('admin.redeem.days'))}{' '}
                              {row.group ? (
                                <span className="views-admin-redeem-view__text-2">
                                  {'('}
                                  {ui.text(row.group.name)}
                                  {')'}
                                </span>
                              ) : null}
                            </>
                          ) : (
                            ui.text(value)
                          )}
                        </span>
                      ),
                      'cell-status': ({ value }: any) => (
                        <span
                          {...ui.dom({
                            className: [
                              'badge',
                              value === 'unused'
                                ? 'badge-success'
                                : value === 'used'
                                  ? 'badge-gray'
                                  : 'badge-danger',
                            ],
                          })}
                        >
                          {ui.text($.t('admin.redeem.status.' + value))}
                        </span>
                      ),
                      'cell-used_by': ({ value, row }: any) => (
                        <span className="views-admin-redeem-view__text-3">
                          {ui.text(
                            row.user?.email ||
                              (value
                                ? $.t('admin.redeem.userPrefix', {
                                    id: value,
                                  })
                                : '-'),
                          )}
                        </span>
                      ),
                      'cell-used_at': ({ value }: any) => (
                        <span className="views-admin-redeem-view__text-3">
                          {ui.text(value ? $.formatDateTime(value) : '-')}
                        </span>
                      ),
                      'cell-expires_at': ({ value, row }: any) => (
                        <span
                          {...ui.dom({
                            className: [
                              'views-admin-redeem-view__text-8',
                              row.status === 'expired'
                                ? 'views-admin-redeem-view__text-9'
                                : 'views-admin-redeem-view__text-10',
                            ],
                          })}
                        >
                          {ui.text(value ? $.formatDateTime(value) : $.t('admin.redeem.neverExpires'))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div className="views-admin-redeem-view__panel-4">
                          {row.status === 'unused' ? (
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleDelete(row)
                                },
                                className: 'views-admin-redeem-view__action',
                              })}
                            >
                              {
                                <svg
                                  className="views-admin-redeem-view__icon-2"
                                  fill="none"
                                  stroke="currentColor"
                                  viewBox="0 0 24 24"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16',
                                      })}
                                    />
                                  }
                                </svg>
                              }
                              {
                                <span className="views-admin-redeem-view__text-4">
                                  {ui.text($.t('common.delete'))}
                                </span>
                              }
                            </LiquidButton>
                          ) : (
                            <span className="views-admin-redeem-view__text-5">{'-'}</span>
                          )}
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () => (
                <>
                  {$.selectedCount > 0 ? (
                    <div className="views-admin-redeem-view__panel-5">
                      {
                        <span className="views-admin-redeem-view__text-6">
                          {ui.text(
                            $.t('admin.redeem.selectedCount', {
                              count: $.selectedCount,
                            }),
                          )}
                        </span>
                      }
                      {
                        <div className="views-admin-redeem-view__panel-6">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                className: 'views-admin-redeem-view__action-2',
                                onClick: $.clearSelectedCodes,
                              })}
                            >
                              {ui.text($.t('admin.redeem.clearSelection'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                size: 'sm',
                                type: 'button',
                                className: 'btn btn-primary btn-sm',
                                onClick: $.openBatchUpdateDialog,
                              })}
                            >
                              {ui.text($.t('admin.redeem.batchUpdate'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.pagination.total > 0 ? (
                    <Pagination
                      {...ui.props({
                        page: $.pagination.page,
                        total: $.pagination.total,
                        pageSize: $.pagination.page_size,
                        onUpdatePage: $.handlePageChange,
                        onUpdatePageSize: $.handlePageSizeChange,
                      })}
                    />
                  ) : null}
                  {$.filters.status === 'unused' ? (
                    <div className="views-admin-redeem-view__panel-7">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'destructive',
                            onClick: () => {
                              $.showDeleteUnusedDialog = true
                            },
                            className: 'btn btn-danger',
                          })}
                        >
                          {ui.text($.t('admin.redeem.deleteAllUnused'))}
                        </LiquidButton>
                      }
                    </div>
                  ) : null}
                </>
              ),
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showDeleteDialog,
            title: $.t('admin.redeem.deleteCode'),
            message: $.t('admin.redeem.deleteCodeConfirm'),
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
            show: $.showDeleteUnusedDialog,
            title: $.t('admin.redeem.deleteAllUnused'),
            message: $.t('admin.redeem.deleteAllUnusedConfirm'),
            confirmText: $.t('admin.redeem.deleteAll'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.confirmDeleteUnused,
            onCancel: () => {
              $.showDeleteUnusedDialog = false
            },
          })}
        />
      }
      {
        <ui.Portal {...ui.props({ to: 'body' })}>
          {$.showGenerateDialog ? (
            <div className="views-admin-redeem-view__panel-8">
              {
                <div
                  {...ui.dom({
                    className: 'views-admin-redeem-view__panel-9',
                    onClick: () => {
                      $.showGenerateDialog = false
                    },
                  })}
                />
              }
              {
                <div className="views-admin-redeem-view__panel-10 card-body">
                  {
                    <h2 className="views-admin-redeem-view__heading">
                      {ui.text($.t('admin.redeem.generateCodesTitle'))}
                    </h2>
                  }
                  {
                    <form
                      {...ui.dom({
                        onSubmit: ui.event(['prevent'], $.handleGenerateCodes),
                        className: 'views-admin-redeem-view__form',
                      })}
                    >
                      {
                        <div>
                          {<label className="input-label">{ui.text($.t('admin.redeem.codeType'))}</label>}
                          {
                            <Select
                              {...ui.props({
                                options: $.typeOptions,
                                modelValue: $.generateForm.type,
                                onUpdateModelValue: ($next: any) => {
                                  $.generateForm.type = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {$.generateForm.type !== 'subscription' ? (
                        <div>
                          {
                            <label className="input-label">
                              {ui.text(
                                $.generateForm.type === 'balance'
                                  ? $.t('admin.redeem.amount')
                                  : $.t('admin.redeem.columns.value'),
                              )}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'number',
                                  step: $.generateForm.type === 'balance' ? '0.01' : '1',
                                  min: $.generateForm.type === 'balance' ? '0.01' : '1',
                                  required: true,
                                  className: 'input',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.generateForm.value,
                                  ($next: any) => {
                                    $.generateForm.value = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      ) : null}
                      {$.generateForm.type === 'subscription' ? (
                        <>
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.redeem.selectGroup'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    options: $.subscriptionGroupOptions,
                                    placeholder: $.t('admin.redeem.selectGroupPlaceholder'),
                                    modelValue: $.generateForm.group_id,
                                    onUpdateModelValue: ($next: any) => {
                                      $.generateForm.group_id = $next
                                    },
                                    slots: {
                                      selected: ({ option }: any) =>
                                        option ? (
                                          <GroupBadge
                                            {...ui.props({
                                              name: (option as unknown as GroupOption).label,
                                              platform: (option as unknown as GroupOption).platform,
                                              subscriptionType: (option as unknown as GroupOption)
                                                .subscriptionType,
                                              rateMultiplier: (option as unknown as GroupOption).rate,
                                            })}
                                          />
                                        ) : (
                                          <span className="views-admin-redeem-view__text-7">
                                            {ui.text($.t('admin.redeem.selectGroupPlaceholder'))}
                                          </span>
                                        ),
                                      option: ({ option, selected }: any) => (
                                        <GroupOptionItem
                                          {...ui.props({
                                            name: (option as unknown as GroupOption).label,
                                            platform: (option as unknown as GroupOption).platform,
                                            subscriptionType: (option as unknown as GroupOption)
                                              .subscriptionType,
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
                            </div>
                          }
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('admin.redeem.validityDays'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'number',
                                      min: '1',
                                      max: '365',
                                      required: true,
                                      className: 'input',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.generateForm.validity_days,
                                      ($next: any) => {
                                        $.generateForm.validity_days = $next
                                      },
                                      ['number'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          }
                        </>
                      ) : null}
                      {
                        <div>
                          {<label className="input-label">{ui.text($.t('admin.redeem.codeExpiry'))}</label>}
                          {
                            <div className="views-admin-redeem-view__panel-12">
                              {ui.list($.redeemCodeExpiryOptions, (option) => (
                                <LiquidButton
                                  key={option.value}
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    onClick: () => {
                                      $.generateForm.expiry_option = option.value
                                    },
                                    className: [
                                      'views-admin-redeem-view__action-8',
                                      $.generateForm.expiry_option === option.value
                                        ? 'views-admin-redeem-view__action-9'
                                        : 'views-admin-redeem-view__action-10',
                                    ],
                                  })}
                                >
                                  {ui.text(option.label)}
                                </LiquidButton>
                              ))}
                            </div>
                          }
                          {$.generateForm.expiry_option === 'custom' ? (
                            <input
                              {...ui.dom(
                                {
                                  type: 'number',
                                  min: '1',
                                  max: '3650',
                                  required: true,
                                  className: 'views-admin-redeem-view__field-3 input',
                                  placeholder: $.t('admin.redeem.customExpiryDays'),
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.generateForm.custom_expiry_days,
                                  ($next: any) => {
                                    $.generateForm.custom_expiry_days = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          ) : null}
                        </div>
                      }
                      {
                        <div>
                          {<label className="input-label">{ui.text($.t('admin.redeem.count'))}</label>}
                          {
                            <input
                              {...ui.dom(
                                { type: 'number', min: '1', max: '100', required: true, className: 'input' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.generateForm.count,
                                  ($next: any) => {
                                    $.generateForm.count = $next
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
                        <div className="views-admin-redeem-view__panel-13">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                type: 'button',
                                onClick: () => {
                                  $.showGenerateDialog = false
                                },
                                className: 'btn btn-secondary',
                              })}
                            >
                              {ui.text($.t('common.cancel'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                type: 'submit',
                                disabled: $.generating,
                                className: 'btn btn-primary',
                              })}
                            >
                              {ui.text(
                                $.generating ? $.t('admin.redeem.generating') : $.t('admin.redeem.generate'),
                              )}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </form>
                  }
                </div>
              }
            </div>
          ) : null}
        </ui.Portal>
      }
      {
        <ui.Portal {...ui.props({ to: 'body' })}>
          {$.showBatchUpdateDialog ? (
            <div className="views-admin-redeem-view__panel-14">
              {
                <div
                  {...ui.dom({
                    className: 'views-admin-redeem-view__panel-9',
                    onClick: $.closeBatchUpdateDialog,
                  })}
                />
              }
              {
                <div className="views-admin-redeem-view__panel-15 card-body">
                  {
                    <h2 className="views-admin-redeem-view__heading-2">
                      {ui.text($.t('admin.redeem.batchUpdateTitle'))}
                    </h2>
                  }
                  {
                    <p className="views-admin-redeem-view__description-2">
                      {ui.text(
                        $.t('admin.redeem.selectedCount', {
                          count: $.selectedCount,
                        }),
                      )}
                    </p>
                  }
                  {
                    <form
                      {...ui.dom({
                        'data-test': 'batch-update-form',
                        className: 'views-admin-redeem-view__form',
                        onSubmit: ui.event(['prevent'], $.handleBatchUpdate),
                      })}
                    >
                      {
                        <div className="views-admin-redeem-view__panel-16">
                          {
                            <label className="views-admin-redeem-view__label">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-test': 'batch-field-status',
                                      type: 'checkbox',
                                      className: 'views-admin-redeem-view__field-4',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.batchUpdateForm.update_status,
                                      ($next: any) => {
                                        $.batchUpdateForm.update_status = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }{' '}
                              {ui.text($.t('admin.redeem.batchFields.status'))}
                            </label>
                          }
                          {$.batchUpdateForm.update_status ? (
                            <Select
                              {...ui.props({
                                'data-test': 'batch-status-select',
                                options: $.batchStatusOptions,
                                modelValue: $.batchUpdateForm.status,
                                onUpdateModelValue: ($next: any) => {
                                  $.batchUpdateForm.status = $next
                                },
                              })}
                            />
                          ) : null}
                        </div>
                      }
                      {
                        <div className="views-admin-redeem-view__panel-16">
                          {
                            <label className="views-admin-redeem-view__label">
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'checkbox', className: 'views-admin-redeem-view__field-4' },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.batchUpdateForm.update_expires_at,
                                      ($next: any) => {
                                        $.batchUpdateForm.update_expires_at = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }{' '}
                              {ui.text($.t('admin.redeem.batchFields.expiresAt'))}
                            </label>
                          }
                          {$.batchUpdateForm.update_expires_at ? (
                            <>
                              {
                                <Select
                                  {...ui.props({
                                    options: $.batchExpiryModeOptions,
                                    modelValue: $.batchUpdateForm.expires_mode,
                                    onUpdateModelValue: ($next: any) => {
                                      $.batchUpdateForm.expires_mode = $next
                                    },
                                  })}
                                />
                              }
                              {$.batchUpdateForm.expires_mode === 'custom' ? (
                                <DateTimePicker
                                  {...ui.props({
                                    type: 'datetime-local',
                                    className: 'input',
                                    modelValue: $.batchUpdateForm.expires_at_local,
                                    onUpdateModelValue: ($next: any) => {
                                      $.batchUpdateForm.expires_at_local = $next
                                    },
                                  })}
                                />
                              ) : null}
                              {$.batchUpdateForm.expires_mode === 'custom' ? (
                                <p className="input-hint">
                                  {ui.text(
                                    $.t('admin.redeem.localTimeZoneHint', {
                                      timezone: $.browserTimeZone,
                                    }),
                                  )}
                                </p>
                              ) : null}
                            </>
                          ) : null}
                        </div>
                      }
                      {
                        <div className="views-admin-redeem-view__panel-16">
                          {
                            <label className="views-admin-redeem-view__label">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      'data-test': 'batch-field-notes',
                                      type: 'checkbox',
                                      className: 'views-admin-redeem-view__field-4',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.batchUpdateForm.update_notes,
                                      ($next: any) => {
                                        $.batchUpdateForm.update_notes = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }{' '}
                              {ui.text($.t('admin.redeem.batchFields.notes'))}
                            </label>
                          }
                          {$.batchUpdateForm.update_notes ? (
                            <textarea
                              {...ui.dom(
                                {
                                  'data-test': 'batch-notes-input',
                                  rows: '3',
                                  className: 'input',
                                  placeholder: $.t('admin.redeem.batchNotesPlaceholder'),
                                },
                                ui.control(
                                  'textarea',
                                  '',
                                  $.batchUpdateForm.notes,
                                  ($next: any) => {
                                    $.batchUpdateForm.notes = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          ) : null}
                        </div>
                      }
                      {
                        <div className="views-admin-redeem-view__panel-16">
                          {
                            <label className="views-admin-redeem-view__label">
                              {
                                <input
                                  {...ui.dom(
                                    { type: 'checkbox', className: 'views-admin-redeem-view__field-4' },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.batchUpdateForm.update_group_id,
                                      ($next: any) => {
                                        $.batchUpdateForm.update_group_id = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }{' '}
                              {ui.text($.t('admin.redeem.batchFields.group'))}
                            </label>
                          }
                          {$.batchUpdateForm.update_group_id ? (
                            <Select
                              {...ui.props({
                                options: $.batchGroupOptions,
                                placeholder: $.t('admin.redeem.selectGroupPlaceholder'),
                                modelValue: $.batchUpdateForm.group_id,
                                onUpdateModelValue: ($next: any) => {
                                  $.batchUpdateForm.group_id = $next
                                },
                              })}
                            />
                          ) : null}
                        </div>
                      }
                      {
                        <div className="views-admin-redeem-view__panel-13">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                type: 'button',
                                onClick: $.closeBatchUpdateDialog,
                                className: 'btn btn-secondary',
                              })}
                            >
                              {ui.text($.t('common.cancel'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-test': 'batch-update-submit',
                                type: 'submit',
                                disabled: $.batchUpdating,
                                className: 'btn btn-primary',
                              })}
                            >
                              {ui.text(
                                $.batchUpdating ? $.t('common.submitting') : $.t('admin.redeem.batchUpdate'),
                              )}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </form>
                  }
                </div>
              }
            </div>
          ) : null}
        </ui.Portal>
      }
      {
        <ui.Portal {...ui.props({ to: 'body' })}>
          {$.showResultDialog ? (
            <div className="views-admin-redeem-view__panel-14">
              {
                <div
                  {...ui.dom({ className: 'views-admin-redeem-view__panel-9', onClick: $.closeResultDialog })}
                />
              }
              {
                <div className="views-admin-redeem-view__panel-17">
                  {
                    <div className="views-admin-redeem-view__panel-18">
                      {
                        <div className="views-admin-redeem-view__panel-19">
                          {
                            <div className="views-admin-redeem-view__panel-20">
                              {
                                <svg
                                  className="views-admin-redeem-view__icon-3"
                                  fill="none"
                                  stroke="currentColor"
                                  viewBox="0 0 24 24"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M5 13l4 4L19 7',
                                      })}
                                    />
                                  }
                                </svg>
                              }
                            </div>
                          }
                          {
                            <div>
                              {
                                <h2 className="views-admin-redeem-view__heading-3">
                                  {ui.text($.t('admin.redeem.generatedSuccessfully'))}
                                </h2>
                              }
                              {
                                <p className="views-admin-redeem-view__description-3">
                                  {ui.text(
                                    $.t('admin.redeem.codesCreated', {
                                      count: $.generatedCodes.length,
                                    }),
                                  )}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            onClick: $.closeResultDialog,
                            className: 'views-admin-redeem-view__action-3',
                          })}
                        >
                          {<Icon {...ui.props({ name: 'x', size: 'md', strokeWidth: 2 })} />}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-redeem-view__panel-21">
                      {
                        <div className="views-admin-redeem-view__panel-22">
                          {
                            <textarea
                              {...ui.dom({
                                readOnly: true,
                                value: $.generatedCodesText,
                                style: {
                                  height: $.textareaHeight,
                                },
                                className: 'views-admin-redeem-view__field-5',
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-redeem-view__panel-23">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            onClick: $.copyGeneratedCodes,
                            className: [
                              'views-admin-redeem-view__action-11 btn',
                              $.copiedAll ? 'btn-success' : 'btn-secondary',
                            ],
                          })}
                        >
                          {!$.copiedAll ? (
                            <Icon {...ui.props({ name: 'copy', size: 'sm', strokeWidth: 2 })} />
                          ) : (
                            <svg
                              className="views-admin-redeem-view__icon-2"
                              fill="none"
                              stroke="currentColor"
                              viewBox="0 0 24 24"
                            >
                              {
                                <path
                                  {...ui.dom({
                                    strokeLinecap: 'round',
                                    strokeLinejoin: 'round',
                                    strokeWidth: '2',
                                    d: 'M5 13l4 4L19 7',
                                  })}
                                />
                              }
                            </svg>
                          )}{' '}
                          {ui.text($.copiedAll ? $.t('admin.redeem.copied') : $.t('admin.redeem.copyAll'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            onClick: $.downloadGeneratedCodes,
                            className: 'views-admin-redeem-view__action-4 btn btn-primary',
                          })}
                        >
                          {<Icon {...ui.props({ name: 'download', size: 'sm', strokeWidth: 2 })} />}{' '}
                          {ui.text($.t('admin.redeem.download'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          ) : null}
        </ui.Portal>
      }
    </AppLayout>
  )
})
