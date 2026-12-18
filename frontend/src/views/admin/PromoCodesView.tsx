import { LiquidButton } from '@/components/liquid'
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
import TablePageLayout from '@/components/layout/TablePageLayout'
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
  const usagesPageSize = ref(20)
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

  const columns = computed<Column[]>(() => [
    { key: 'code', label: t('admin.promo.columns.code') },
    { key: 'bonus_amount', label: t('admin.promo.columns.bonusAmount'), sortable: true },
    { key: 'usage', label: t('admin.promo.columns.usage') },
    { key: 'status', label: t('admin.promo.columns.status'), sortable: true },
    { key: 'expires_at', label: t('admin.promo.columns.expiresAt'), sortable: true },
    { key: 'created_at', label: t('admin.promo.columns.createdAt'), sortable: true },
    { key: 'actions', label: t('admin.promo.columns.actions') },
  ])

  // Helpers
  const getStatusClass = (status: string, row: PromoCode) => {
    if (row.expires_at && new Date(row.expires_at) < new Date()) {
      return 'badge-danger'
    }
    if (row.max_uses > 0 && row.used_count >= row.max_uses) {
      return 'badge-gray'
    }
    return status === 'active' ? 'badge-success' : 'badge-gray'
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
      const response = await adminAPI.promo.list(
        pagination.page,
        pagination.page_size,
        {
          status: filters.status || undefined,
          search: searchQuery.value || undefined,
          sort_by: sortState.sort_by,
          sort_order: sortState.sort_order,
        },
        { signal: currentController.signal },
      )
      if (currentController.signal.aborted || abortController !== currentController) return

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

  const loadUsages = async () => {
    if (!currentViewingCode.value) return
    usagesLoading.value = true
    usages.value = []

    try {
      const response = await adminAPI.promo.getUsages(
        currentViewingCode.value.id,
        usagesPage.value,
        usagesPageSize.value,
      )
      usages.value = response.items
      usagesTotal.value = response.total
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.promo.failedToLoadUsages'))
    } finally {
      usagesLoading.value = false
    }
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
    getStatusClass,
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
                        className: $.loading ? 'views-admin-promo-codes-view__icon-5' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    onClick: () => {
                      $.showCreateDialog = true
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'plus',
                        size: 'md',
                        className: 'views-admin-promo-codes-view__icon',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.promo.createCode'))}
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
                        <div className="views-admin-promo-codes-view__panel-2">
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'text',
                                  placeholder: $.t('admin.promo.searchCodes'),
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
                            options: $.filterStatusOptions,
                            className: 'views-admin-promo-codes-view__field',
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
                </div>
              ),
              table: () => (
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
                      'cell-code': ({ value }: any) => (
                        <div className="views-admin-promo-codes-view__panel-4">
                          {<code className="views-admin-promo-codes-view__code">{ui.text(value)}</code>}
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.copyToClipboard(value)
                                },
                                className: [
                                  'views-admin-promo-codes-view__action-5',
                                  $.copiedCode === value
                                    ? 'views-admin-promo-codes-view__action-6'
                                    : 'views-admin-promo-codes-view__action-7',
                                ],
                                title:
                                  $.copiedCode === value
                                    ? $.t('admin.promo.copied')
                                    : $.t('keys.copyToClipboard'),
                              })}
                            >
                              {$.copiedCode !== value ? (
                                <Icon {...ui.props({ name: 'copy', size: 'sm', strokeWidth: 2 })} />
                              ) : (
                                <svg
                                  className="views-admin-promo-codes-view__icon-2"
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
                      'cell-bonus_amount': ({ value }: any) => (
                        <span className="views-admin-promo-codes-view__text">
                          {ui.text($.formatPoints(value))}
                        </span>
                      ),
                      'cell-usage': ({ row }: any) => (
                        <span className="views-admin-promo-codes-view__text-2">
                          {ui.text(row.used_count)}
                          {' / '}
                          {ui.text(row.max_uses === 0 ? '∞' : row.max_uses)}
                        </span>
                      ),
                      'cell-status': ({ value, row }: any) => (
                        <span {...ui.dom({ className: ['badge', $.getStatusClass(value, row)] })}>
                          {ui.text($.getStatusLabel(value, row))}
                        </span>
                      ),
                      'cell-expires_at': ({ value }: any) => (
                        <span className="views-admin-promo-codes-view__text-3">
                          {ui.text(value ? $.formatDateTime(value) : $.t('admin.promo.neverExpires'))}
                        </span>
                      ),
                      'cell-created_at': ({ value }: any) => (
                        <span className="views-admin-promo-codes-view__text-3">
                          {ui.text($.formatDateTime(value))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div className="views-admin-promo-codes-view__panel-5">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.copyRegisterLink(row)
                                },
                                className: 'views-admin-promo-codes-view__action',
                                title: $.t('admin.promo.copyRegisterLink'),
                              })}
                            >
                              {<Icon {...ui.props({ name: 'link', size: 'sm' })} />}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleViewUsages(row)
                                },
                                className: 'views-admin-promo-codes-view__action-2',
                                title: $.t('admin.promo.viewUsages'),
                              })}
                            >
                              {<Icon {...ui.props({ name: 'eye', size: 'sm' })} />}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleEdit(row)
                                },
                                className: 'views-admin-promo-codes-view__action-3',
                                title: $.t('common.edit'),
                              })}
                            >
                              {<Icon {...ui.props({ name: 'edit', size: 'sm' })} />}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleDelete(row)
                                },
                                className: 'views-admin-promo-codes-view__action-4',
                                title: $.t('common.delete'),
                              })}
                            >
                              {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                            </LiquidButton>
                          }
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () =>
                $.pagination.total > 0 ? (
                  <Pagination
                    {...ui.props({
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
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        type: 'submit',
                        form: 'create-promo-form',
                        disabled: $.creating,
                        className: 'btn btn-primary',
                      })}
                    >
                      {ui.text($.creating ? $.t('common.creating') : $.t('common.create'))}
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
                    <input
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
                    <input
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
                    <input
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
                    <textarea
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
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        type: 'submit',
                        form: 'edit-promo-form',
                        disabled: $.updating,
                        className: 'btn btn-primary',
                      })}
                    >
                      {ui.text($.updating ? $.t('common.saving') : $.t('common.save'))}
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
                id: 'edit-promo-form',
                onSubmit: ui.event(['prevent'], $.handleUpdate),
                className: 'views-admin-promo-codes-view__form',
              })}
            >
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.promo.code'))}</label>}
                  {
                    <input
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
                    <input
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
                    <input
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
                    <textarea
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
                        className: 'btn btn-secondary',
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
              {$.usagesTotal > $.usagesPageSize ? (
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
