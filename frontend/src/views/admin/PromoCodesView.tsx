import { readListPage, usePageRequest } from '@/composables/usePageRequest'
import { useListColumns } from '@/composables/useListColumns'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { LiquidBadge, LiquidButton, LiquidInput, LiquidTextarea, LiquidSelect } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useClipboard } from '@/composables/useClipboard'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { adminAPI } from '@/api/admin'
import { formatDateTime, formatDateTimeLocalInput, formatPoints } from '@/utils/format'
import type { PromoCode, PromoCodeUsage } from '@/types'
import type { Column } from '@/components/common/types'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view('PromoCodesView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const { copyToClipboard: clipboardCopy } = useClipboard()

  // State
  const codes = ref<PromoCode[]>([])
  const loading = ref(true)
  const creating = ref(false)
  const updating = ref(false)
  const searchQuery = ref('')
  const copiedCode = ref<string | null>(null)

  const filters = reactive({
    status: '',
  })

  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
  })
  const sortState = reactive({
    sort_by: 'created_at',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  // Dialogs
  const showCreateDialog = ref(false)
  const showEditDialog = ref(false)
  const showDeleteDialog = ref(false)
  const showUsagesDialog = ref(false)

  const editingCode = ref<PromoCode | null>(null)
  const deletingCode = ref<PromoCode | null>(null)

  // Usages
  const usages = ref<PromoCodeUsage[]>([])
  const usagesLoading = ref(false)
  const currentViewingCode = ref<PromoCode | null>(null)
  const usagesPage = ref(1)
  const usagesPageSize = ref(getPersistedPageSize())
  const usagesTotal = ref(0)

  // Forms
  const createForm = reactive({
    code: '',
    bonus_amount: 1,
    bonus_validity_days: 90,
    max_uses: 0,
    expires_at_str: '',
    notes: '',
  })

  const editForm = reactive({
    code: '',
    bonus_amount: 0,
    bonus_validity_days: 90,
    max_uses: 0,
    status: 'active' as 'active' | 'disabled',
    expires_at_str: '',
    notes: '',
  })

  // Options
  const filterStatusOptions = computed(() => [
    { value: '', label: t('admin.promo.allStatus') },
    { value: 'active', label: t('admin.promo.statusActive') },
    { value: 'disabled', label: t('admin.promo.statusDisabled') },
  ])

  const statusOptions = computed(() => [
    { value: 'active', label: t('admin.promo.statusActive') },
    { value: 'disabled', label: t('admin.promo.statusDisabled') },
  ])

  const allColumns = computed<Column[]>(() => [
    { key: 'code', label: t('admin.promo.columns.code') },
    { key: 'bonus_amount', label: t('admin.promo.columns.bonusAmount'), sortable: true },
    { key: 'usage', label: t('admin.promo.columns.usage') },
    { key: 'status', label: t('admin.promo.columns.status'), sortable: true },
    { key: 'expires_at', label: t('admin.promo.columns.expiresAt'), sortable: true },
    { key: 'created_at', label: t('admin.promo.columns.createdAt'), sortable: true },
    { key: 'actions', label: t('admin.promo.columns.actions') },
  ])
  const columnSettings = useListColumns('promo-codes', () => allColumns.value)
  const { columns } = columnSettings

  // Helpers
  const getStatusVariant = (
    status: string,
    row: PromoCode,
  ): 'destructive' | 'secondary' | 'success' => {
    if (row.expires_at && new Date(row.expires_at) < new Date()) {
      return 'destructive'
    }
    if (row.max_uses > 0 && row.used_count >= row.max_uses) {
      return 'secondary'
    }
    return status === 'active' ? 'success' : 'secondary'
  }

  const getStatusLabel = (status: string, row: PromoCode) => {
    if (row.expires_at && new Date(row.expires_at) < new Date()) {
      return t('admin.promo.statusExpired')
    }
    if (row.max_uses > 0 && row.used_count >= row.max_uses) {
      return t('admin.promo.statusMaxUsed')
    }
    return status === 'active' ? t('admin.promo.statusActive') : t('admin.promo.statusDisabled')
  }

  // API calls
  let abortController: AbortController | null = null

  const loadCodes = async () => {
    if (abortController) {
      abortController.abort()
    }
    const currentController = new AbortController()
    abortController = currentController
    loading.value = true

    try {
      const response = await readListPage(pagination.page, next => adminAPI.promo.list(
        next,
        pagination.page_size,
        {
          status: filters.status || undefined,
          search: searchQuery.value || undefined,
          sort_by: sortState.sort_by,
          sort_order: sortState.sort_order,
        },
        { signal: currentController.signal },
      ), () => !currentController.signal.aborted)
      if (currentController.signal.aborted || abortController !== currentController) return

      pagination.page = response.page
      codes.value = response.items
      pagination.total = response.total
    } catch (error: any) {
      if (
        currentController.signal.aborted ||
        abortController !== currentController ||
        error?.name === 'AbortError' ||
        error?.code === 'ERR_CANCELED'
      ) {
        return
      }
      appStore.showError(t('admin.promo.failedToLoad'))
      console.error('Error loading promo codes:', error)
    } finally {
      if (abortController === currentController) {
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

  const copyToClipboard = async (text: string) => {
    const success = await clipboardCopy(text, t('admin.promo.copied'))
    if (success) {
      copiedCode.value = text
      setTimeout(() => {
        copiedCode.value = null
      }, 2000)
    }
  }

  // Create
  const handleCreate = async () => {
    creating.value = true
    try {
      await adminAPI.promo.create({
        code: createForm.code || undefined,
        bonus_amount: createForm.bonus_amount,
        bonus_validity_days: createForm.bonus_validity_days,
        max_uses: createForm.max_uses,
        expires_at: createForm.expires_at_str
          ? Math.floor(new Date(createForm.expires_at_str).getTime() / 1000)
          : undefined,
        notes: createForm.notes || undefined,
      })
      appStore.showSuccess(t('admin.promo.codeCreated'))
      showCreateDialog.value = false
      resetCreateForm()
      loadCodes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.promo.failedToCreate'))
    } finally {
      creating.value = false
    }
  }

  const resetCreateForm = () => {
    createForm.code = ''
    createForm.bonus_amount = 1
    createForm.bonus_validity_days = 90
    createForm.max_uses = 0
    createForm.expires_at_str = ''
    createForm.notes = ''
  }

  // Edit
  const handleEdit = (code: PromoCode) => {
    editingCode.value = code
    editForm.code = code.code
    editForm.bonus_amount = code.bonus_amount
    editForm.bonus_validity_days = code.bonus_validity_days || 90
    editForm.max_uses = code.max_uses
    editForm.status = code.status
    editForm.expires_at_str = code.expires_at
      ? formatDateTimeLocalInput(Math.floor(new Date(code.expires_at).getTime() / 1000))
      : ''
    editForm.notes = code.notes || ''
    showEditDialog.value = true
  }

  const closeEditDialog = () => {
    showEditDialog.value = false
    editingCode.value = null
  }

  const handleUpdate = async () => {
    if (!editingCode.value) return

    updating.value = true
    try {
      await adminAPI.promo.update(editingCode.value.id, {
        code: editForm.code,
        bonus_amount: editForm.bonus_amount,
        bonus_validity_days: editForm.bonus_validity_days,
        max_uses: editForm.max_uses,
        status: editForm.status,
        expires_at: editForm.expires_at_str
          ? Math.floor(new Date(editForm.expires_at_str).getTime() / 1000)
          : 0,
        notes: editForm.notes,
      })
      appStore.showSuccess(t('admin.promo.codeUpdated'))
      closeEditDialog()
      loadCodes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.promo.failedToUpdate'))
    } finally {
      updating.value = false
    }
  }

  // Copy Register Link
  const copyRegisterLink = async (code: PromoCode) => {
    const baseUrl = window.location.origin
    const registerLink = `${baseUrl}/register?promo=${encodeURIComponent(code.code)}`

    try {
      await navigator.clipboard.writeText(registerLink)
      appStore.showSuccess(t('admin.promo.registerLinkCopied'))
    } catch (error) {
      // Fallback for older browsers
      const textArea = document.createElement('textarea')
      textArea.value = registerLink
      document.body.appendChild(textArea)
      textArea.select()
      document.execCommand('copy')
      document.body.removeChild(textArea)
      appStore.showSuccess(t('admin.promo.registerLinkCopied'))
    }
  }

  // Delete
  const handleDelete = (code: PromoCode) => {
    deletingCode.value = code
    showDeleteDialog.value = true
  }

  const confirmDelete = async () => {
    if (!deletingCode.value) return

    try {
      await adminAPI.promo.delete(deletingCode.value.id)
      appStore.showSuccess(t('admin.promo.codeDeleted'))
      showDeleteDialog.value = false
      deletingCode.value = null
      loadCodes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.promo.failedToDelete'))
    }
  }

  // View Usages
  const handleViewUsages = async (code: PromoCode) => {
    currentViewingCode.value = code
    showUsagesDialog.value = true
    usagesPage.value = 1
    await loadUsages()
  }

  const usageRequest = usePageRequest(usagesLoading)
  const loadUsages = () => {
    const code = currentViewingCode.value
    if (!code) return
    return usageRequest.load(usagesPage.value,
      page => adminAPI.promo.getUsages(code.id, page, usagesPageSize.value),
      data => {
        usages.value = data.items
        usagesPage.value = data.page
        usagesTotal.value = data.total
      },
      () => {
        usages.value = []
        usagesPage.value = 1
        usagesTotal.value = 0
        appStore.showError(t('admin.promo.failedToLoadUsages'))
      },
    )
  }

  const handleUsagesPageChange = (page: number) => {
    usagesPage.value = page
    loadUsages()
  }

  onMounted(() => {
    loadCodes()
  })

  onUnmounted(() => {
    clearTimeout(searchTimeout)
    abortController?.abort()
  })

  const $ = ui.bindings({
    loadCodes,
    loading,
    t,
    showCreateDialog,
    handleSearch,
    searchQuery,
    filterStatusOptions,
    filters,
    columns,
    codes,
    handleSort,
    copyToClipboard,
    copiedCode,
    formatPoints,
    getStatusVariant,
    getStatusLabel,
    formatDateTime,
    copyRegisterLink,
    handleViewUsages,
    handleEdit,
    handleDelete,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    creating,
    handleCreate,
    createForm,
    showEditDialog,
    closeEditDialog,
    updating,
    handleUpdate,
    editForm,
    statusOptions,
    showUsagesDialog,
    usagesLoading,
    usages,
    usagesPage,
    usagesTotal,
    usagesPageSize,
    handleUsagesPageChange,
    loadUsages,
    showDeleteDialog,
    confirmDelete,
  })
  return () => (
    <AppLayout>
      {
        <AdminPageLayout
          {...ui.props({
            slots: {
              actions: () => (
                <>
                  {columnSettings.picker()}
                  {
                    <LiquidButton
                      variant="outline" size="icon" disabled={$.loading} onClick={$.loadCodes}
                      aria-label={$.t('common.refresh')} title={$.t('common.refresh')}
                    >
                      <Icon name="refresh" size="md" className={$.loading ? 'animate-spin' : ''} />
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        onClick: () => {
                          $.showCreateDialog = true
                        },
                      })}
                    >
                      {
                        <Icon name="plus" size="md" />
                      }{' '}
                      {ui.text($.t('admin.promo.createCode'))}
                    </LiquidButton>
                  }
                </>
              ),
              filters: () => (
                <div className="flex w-full min-w-0 flex-wrap items-center gap-2">
                  <InputGroup className="w-full md:w-auto md:min-w-52 md:flex-1">
                    <InputGroupAddon align="inline-start">
                      <Icon name="search" size="sm" />
                    </InputGroupAddon>
                    <InputGroupInput
                      type="text"
                      aria-label={$.t('admin.promo.searchCodes')}
                      placeholder={$.t('admin.promo.searchCodes')}
                      value={$.searchQuery}
                      onInput={$.handleSearch}
                      onChange={(event) => { $.searchQuery = event.currentTarget.value }}
                    />
                  </InputGroup>
                  <LiquidSelect
                    className="min-w-0 flex-[1_1_9rem] md:max-w-52"
                    label={$.t('admin.promo.columns.status')}
                    options={$.filterStatusOptions}
                    value={$.filters.status}
                    onChange={(value) => {
                      $.filters.status = value
                      $.loadCodes()
                    }}
                  />
                </div>
              ),
              default: () => (
                <DataTable
                  {...ui.props({
                    columns: $.columns,
                    data: $.codes,
                    loading: $.loading,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    onSort: $.handleSort,
                    slots: {
                      'cell-code': ({ value }: any) => {
                        const copied = $.copiedCode === value
                        const label = copied ? $.t('admin.promo.copied') : $.t('keys.copyToClipboard')
                        return (
                          <div className="inline-flex max-w-full items-center gap-1">
                            <code className="font-semibold tabular-nums">{ui.text(value)}</code>
                            <Tooltip>
                              <TooltipTrigger render={
                                <LiquidButton variant="ghost" size="icon-sm" aria-label={label}
                                  onClick={() => $.copyToClipboard(value)} />
                              }>
                                <Icon name={copied ? 'check' : 'copy'} size="sm" strokeWidth={2} />
                              </TooltipTrigger>
                              <TooltipContent>{label}</TooltipContent>
                            </Tooltip>
                          </div>
                        )
                      },
                      'cell-bonus_amount': ({ value }: any) => (
                        <span className="font-semibold tabular-nums">
                          {ui.text($.formatPoints(value))}
                        </span>
                      ),
                      'cell-usage': ({ row }: any) => (
                        <span className="tabular-nums">
                          {ui.text(row.used_count)}
                          {' / '}
                          {ui.text(row.max_uses === 0 ? '∞' : row.max_uses)}
                        </span>
                      ),
                      'cell-status': ({ value, row }: any) => (
                        <LiquidBadge size="sm" variant={$.getStatusVariant(value, row)}>
                          {ui.text($.getStatusLabel(value, row))}
                        </LiquidBadge>
                      ),
                      'cell-expires_at': ({ value }: any) => (
                        <span className="text-sm text-muted-foreground tabular-nums">
                          {ui.text(value ? $.formatDateTime(value) : $.t('admin.promo.neverExpires'))}
                        </span>
                      ),
                      'cell-created_at': ({ value }: any) => (
                        <span className="text-sm text-muted-foreground tabular-nums">
                          {ui.text($.formatDateTime(value))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div className="inline-flex items-center gap-1">
                          {([
                            { icon: 'link', label: $.t('admin.promo.copyRegisterLink'), onClick: () => $.copyRegisterLink(row) },
                            { icon: 'eye', label: $.t('admin.promo.viewUsages'), onClick: () => $.handleViewUsages(row) },
                            { icon: 'edit', label: $.t('common.edit'), onClick: () => $.handleEdit(row) },
                            { icon: 'trash', label: $.t('common.delete'), onClick: () => $.handleDelete(row) },
                          ] as const).map((action) => (
                            <Tooltip key={action.icon}>
                              <TooltipTrigger render={
                                <LiquidButton variant="ghost" size="icon-sm"
                                  className={action.icon === 'trash' ? 'text-destructive' : undefined}
                                  aria-label={action.label} onClick={action.onClick} />
                              }>
                                <Icon name={action.icon} size="sm" />
                              </TooltipTrigger>
                              <TooltipContent>{action.label}</TooltipContent>
                            </Tooltip>
                          ))}
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () => (
                <Pagination
                  {...ui.props({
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
      {
        <BaseDialog
          {...ui.props({
            show: $.showCreateDialog,
            title: $.t('admin.promo.createCode'),
            width: 'normal',
            onClose: () => {
              $.showCreateDialog = false
            },
            slots: {
              footer: () => (
                <div className="views-admin-promo-codes-view__panel-6">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        onClick: () => {
                          $.showCreateDialog = false
                        },
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'submit',
                        form: 'create-promo-form',
                        disabled: $.creating,
                        className: '',
                      })}
                    >
                      {ui.text($.creating ? $.t('common.creating') : $.t('common.create'))}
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
                id: 'create-promo-form',
                onSubmit: ui.event(['prevent'], $.handleCreate),
                className: 'views-admin-promo-codes-view__form',
              })}
            >
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.promo.code'))}{' '}
                      {
                        <span className="views-admin-promo-codes-view__text-4">
                          {'('}
                          {ui.text($.t('admin.promo.autoGenerate'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'text',
                          className: 'views-admin-promo-codes-view__field-2 input',
                          placeholder: $.t('admin.promo.codePlaceholder'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.createForm.code,
                          ($next: any) => {
                            $.createForm.code = $next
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
                <div>
                  {<label className="input-label">{ui.text($.t('admin.promo.bonusAmount'))}</label>}
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'number', step: '0.01', min: '0', required: true, className: 'input' },
                        ui.control(
                          'input',
                          'number',
                          $.createForm.bonus_amount,
                          ($next: any) => {
                            $.createForm.bonus_amount = $next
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
                      {ui.text($.t('admin.promo.maxUses'))}{' '}
                      {
                        <span className="views-admin-promo-codes-view__text-4">
                          {'('}
                          {ui.text($.t('admin.promo.zeroUnlimited'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'number', min: '0', className: 'input' },
                        ui.control(
                          'input',
                          'number',
                          $.createForm.max_uses,
                          ($next: any) => {
                            $.createForm.max_uses = $next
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
                      {ui.text($.t('admin.promo.expiresAt'))}{' '}
                      {
                        <span className="views-admin-promo-codes-view__text-4">
                          {'('}
                          {ui.text($.t('common.optional'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <DateTimePicker
                      {...ui.props({
                        type: 'datetime-local',
                        className: 'input',
                        modelValue: $.createForm.expires_at_str,
                        onUpdateModelValue: ($next: any) => {
                          $.createForm.expires_at_str = $next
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
                      {ui.text($.t('admin.promo.notes'))}{' '}
                      {
                        <span className="views-admin-promo-codes-view__text-4">
                          {'('}
                          {ui.text($.t('common.optional'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <LiquidTextarea
                      {...ui.dom(
                        { rows: '2', className: 'input', placeholder: $.t('admin.promo.notesPlaceholder') },
                        ui.control(
                          'textarea',
                          '',
                          $.createForm.notes,
                          ($next: any) => {
                            $.createForm.notes = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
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
            show: $.showEditDialog,
            title: $.t('admin.promo.editCode'),
            width: 'normal',
            onClose: $.closeEditDialog,
            slots: {
              footer: () => (
                <div className="views-admin-promo-codes-view__panel-6">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        onClick: $.closeEditDialog,
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'submit',
                        form: 'edit-promo-form',
                        disabled: $.updating,
                        className: '',
                      })}
                    >
                      {ui.text($.updating ? $.t('common.saving') : $.t('common.save'))}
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
                id: 'edit-promo-form',
                onSubmit: ui.event(['prevent'], $.handleUpdate),
                className: 'views-admin-promo-codes-view__form',
              })}
            >
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.promo.code'))}</label>}
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'text', className: 'views-admin-promo-codes-view__field-2 input' },
                        ui.control(
                          'input',
                          'text',
                          $.editForm.code,
                          ($next: any) => {
                            $.editForm.code = $next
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
                <div>
                  {<label className="input-label">{ui.text($.t('admin.promo.bonusAmount'))}</label>}
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'number', step: '0.01', min: '0', required: true, className: 'input' },
                        ui.control(
                          'input',
                          'number',
                          $.editForm.bonus_amount,
                          ($next: any) => {
                            $.editForm.bonus_amount = $next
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
                      {ui.text($.t('admin.promo.maxUses'))}{' '}
                      {
                        <span className="views-admin-promo-codes-view__text-4">
                          {'('}
                          {ui.text($.t('admin.promo.zeroUnlimited'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'number', min: '0', className: 'input' },
                        ui.control(
                          'input',
                          'number',
                          $.editForm.max_uses,
                          ($next: any) => {
                            $.editForm.max_uses = $next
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
                  {<label className="input-label">{ui.text($.t('admin.promo.status'))}</label>}
                  {
                    <Select
                      {...ui.props({
                        options: $.statusOptions,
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
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.promo.expiresAt'))}{' '}
                      {
                        <span className="views-admin-promo-codes-view__text-4">
                          {'('}
                          {ui.text($.t('common.optional'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <DateTimePicker
                      {...ui.props({
                        type: 'datetime-local',
                        className: 'input',
                        modelValue: $.editForm.expires_at_str,
                        onUpdateModelValue: ($next: any) => {
                          $.editForm.expires_at_str = $next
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
                      {ui.text($.t('admin.promo.notes'))}{' '}
                      {
                        <span className="views-admin-promo-codes-view__text-4">
                          {'('}
                          {ui.text($.t('common.optional'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <LiquidTextarea
                      {...ui.dom(
                        { rows: '2', className: 'input' },
                        ui.control(
                          'textarea',
                          '',
                          $.editForm.notes,
                          ($next: any) => {
                            $.editForm.notes = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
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
            show: $.showUsagesDialog,
            title: $.t('admin.promo.usageRecords'),
            width: 'wide',
            onClose: () => {
              $.showUsagesDialog = false
            },
            slots: {
              footer: () => (
                <div className="views-admin-promo-codes-view__panel-15">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        onClick: () => {
                          $.showUsagesDialog = false
                        },
                        className: '',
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
          {$.usagesLoading ? (
            <div className="views-admin-promo-codes-view__panel-7">
              {
                <Icon
                  {...ui.props({
                    name: 'refresh',
                    size: 'lg',
                    className: 'views-admin-promo-codes-view__icon-3',
                  })}
                />
              }
            </div>
          ) : $.usages.length === 0 ? (
            <div className="views-admin-promo-codes-view__panel-8">
              {ui.text($.t('admin.promo.noUsages'))}
            </div>
          ) : (
            <div className="views-admin-promo-codes-view__panel-9">
              {ui.list($.usages, (usage) => (
                <div key={usage.id} className="views-admin-promo-codes-view__panel-10">
                  {
                    <div className="views-admin-promo-codes-view__panel-11">
                      {
                        <div className="views-admin-promo-codes-view__panel-12">
                          {
                            <Icon
                              {...ui.props({
                                name: 'user',
                                size: 'sm',
                                className: 'views-admin-promo-codes-view__icon-4',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <p className="views-admin-promo-codes-view__text">
                              {ui.text(
                                usage.user?.email ||
                                  $.t('admin.promo.userPrefix', {
                                    id: usage.user_id,
                                  }),
                              )}
                            </p>
                          }
                          {
                            <p className="views-admin-promo-codes-view__description">
                              {ui.text($.formatDateTime(usage.used_at))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-promo-codes-view__panel-13">
                      {
                        <span className="views-admin-promo-codes-view__text-5">
                          {' +'}
                          {ui.text($.formatPoints(usage.bonus_amount))}
                        </span>
                      }
                    </div>
                  }
                </div>
              ))}
              {$.usagesTotal > 0 ? (
                <div className="views-admin-promo-codes-view__panel-14">
                  {
                    <Pagination
                      {...ui.props({
                        page: $.usagesPage,
                        total: $.usagesTotal,
                        pageSize: $.usagesPageSize,
                        onUpdatePage: $.handleUsagesPageChange,
                        onUpdatePageSize: (size: number) => {
                          $.usagesPageSize = size
                          $.usagesPage = 1
                          $.loadUsages()
                        },
                      })}
                    />
                  }
                </div>
              ) : null}
            </div>
          )}
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showDeleteDialog,
            title: $.t('admin.promo.deleteCode'),
            message: $.t('admin.promo.deleteCodeConfirm'),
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
    </AppLayout>
  )
})
