import { readListPage } from '@/composables/usePageRequest'
import { useListColumns } from '@/composables/useListColumns'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { LiquidButton, LiquidInput, LiquidTextarea, LiquidBadge, LiquidSelect } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { computed, onMounted, onUnmounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { adminAPI } from '@/api/admin'
import { formatDateTime, formatDateTimeLocalInput, parseDateTimeLocalInput } from '@/utils/format'
import type { Announcement, AnnouncementTargeting } from '@/types'
import type { Column } from '@/components/common/types'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Select from '@/components/common/Select'
import EmptyState from '@/components/common/EmptyState'
import Icon from '@/components/icons/Icon'
import AnnouncementTargetingEditor from '@/components/admin/announcements/AnnouncementTargetingEditor'
import AnnouncementReadStatusDialog from '@/components/admin/announcements/AnnouncementReadStatusDialog'
import AnnouncementPopup from '@/components/common/AnnouncementPopup'

import * as ui from '@/ui/view'

export default ui.view('AnnouncementsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const announcements = ref<Announcement[]>([])
  const loading = ref(true)

  const filters = reactive({
    status: '',
  })
  const searchQuery = ref('')

  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
    pages: 0,
  })

  const sortState = reactive({
    sort_by: 'created_at',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  const statusFilterOptions = computed(() => [
    { value: '', label: t('admin.announcements.allStatus') },
    { value: 'draft', label: t('admin.announcements.statusLabels.draft') },
    { value: 'active', label: t('admin.announcements.statusLabels.active') },
    { value: 'archived', label: t('admin.announcements.statusLabels.archived') },
  ])

  const statusOptions = computed(() => [
    { value: 'draft', label: t('admin.announcements.statusLabels.draft') },
    { value: 'active', label: t('admin.announcements.statusLabels.active') },
    { value: 'archived', label: t('admin.announcements.statusLabels.archived') },
  ])

  const notifyModeOptions = computed(() => [
    { value: 'silent', label: t('admin.announcements.notifyModeLabels.silent') },
    { value: 'popup', label: t('admin.announcements.notifyModeLabels.popup') },
    { value: 'banner', label: t('admin.announcements.notifyModeLabels.banner') },
  ])

  const allColumns = computed<Column[]>(() => [
    { key: 'title', label: t('admin.announcements.columns.title'), sortable: true },
    { key: 'status', label: t('admin.announcements.columns.status'), sortable: true },
    { key: 'notify_mode', label: t('admin.announcements.columns.notifyMode'), sortable: true },
    { key: 'targeting', label: t('admin.announcements.columns.targeting') },
    { key: 'timeRange', label: t('admin.announcements.columns.timeRange') },
    { key: 'created_at', label: t('admin.announcements.columns.createdAt'), sortable: true },
    { key: 'actions', label: t('admin.announcements.columns.actions') },
  ])
  const columnSettings = useListColumns('announcements', () => allColumns.value)
  const { columns } = columnSettings

  const statusLabel = (status: string) => {
    if (status === 'draft') return t('admin.announcements.statusLabels.draft')
    if (status === 'active') return t('admin.announcements.statusLabels.active')
    if (status === 'archived') return t('admin.announcements.statusLabels.archived')
    return status
  }

  const targetingSummary = (targeting: AnnouncementTargeting) => {
    const anyOf = targeting?.any_of ?? []
    if (!anyOf || anyOf.length === 0) return t('admin.announcements.targetingSummaryAll')
    return t('admin.announcements.targetingSummaryCustom', { groups: anyOf.length })
  }

  // ===== CRUD / list =====
  let currentController: AbortController | null = null

  async function loadAnnouncements() {
    currentController?.abort()
    const requestController = new AbortController()
    currentController = requestController
    const { signal } = requestController

    try {
      loading.value = true
      const res = await readListPage(pagination.page, next => adminAPI.announcements.list(
        next,
        pagination.page_size,
        {
          status: filters.status || undefined,
          search: searchQuery.value || undefined,
          sort_by: sortState.sort_by,
          sort_order: sortState.sort_order,
        },
        { signal },
      ), () => !signal.aborted)

      if (signal.aborted || currentController !== requestController) return

      pagination.page = res.page
      announcements.value = res.items
      pagination.total = res.total
      pagination.pages = res.pages
      pagination.page = res.page
      pagination.page_size = res.page_size
    } catch (error: any) {
      if (
        signal.aborted ||
        currentController !== requestController ||
        error?.name === 'AbortError' ||
        error?.code === 'ERR_CANCELED'
      ) {
        return
      }
      console.error('Error loading announcements:', error)
      appStore.showError(error.response?.data?.detail || t('admin.announcements.failedToLoad'))
    } finally {
      if (currentController === requestController) {
        loading.value = false
        currentController = null
      }
    }
  }

  function handlePageChange(page: number) {
    pagination.page = page
    loadAnnouncements()
  }

  function handlePageSizeChange(pageSize: number) {
    pagination.page_size = pageSize
    pagination.page = 1
    loadAnnouncements()
  }

  function handleStatusChange() {
    pagination.page = 1
    loadAnnouncements()
  }

  function handleSort(key: string, order: 'asc' | 'desc') {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    loadAnnouncements()
  }

  let searchDebounceTimer: number | null = null
  function handleSearch() {
    if (searchDebounceTimer) window.clearTimeout(searchDebounceTimer)
    searchDebounceTimer = window.setTimeout(() => {
      pagination.page = 1
      loadAnnouncements()
    }, 300)
  }

  // ===== Create/Edit dialog =====
  const showEditDialog = ref(false)
  const saving = ref(false)
  const editingAnnouncement = ref<Announcement | null>(null)

  const isEditing = computed(() => !!editingAnnouncement.value)

  const form = reactive({
    title: '',
    content: '',
    status: 'draft',
    notify_mode: 'silent',
    starts_at_str: '',
    ends_at_str: '',
    targeting: { any_of: [] } as AnnouncementTargeting,
  })

  function resetForm() {
    form.title = ''
    form.content = ''
    form.status = 'draft'
    form.notify_mode = 'silent'
    form.starts_at_str = ''
    form.ends_at_str = ''
    form.targeting = { any_of: [] }
  }

  function handleNotifyModeChange(value: string | number | boolean | null) {
    if (value !== 'silent') return
    form.starts_at_str = ''
    form.ends_at_str = ''
    form.targeting = { any_of: [] }
  }

  function fillFormFromAnnouncement(a: Announcement) {
    form.title = a.title
    form.content = a.content
    form.status = a.status
    form.notify_mode = a.notify_mode || 'silent'

    // Backend returns RFC3339 strings
    form.starts_at_str =
      form.notify_mode === 'silent' || !a.starts_at
        ? ''
        : formatDateTimeLocalInput(Math.floor(new Date(a.starts_at).getTime() / 1000))
    form.ends_at_str =
      form.notify_mode === 'silent' || !a.ends_at
        ? ''
        : formatDateTimeLocalInput(Math.floor(new Date(a.ends_at).getTime() / 1000))

    form.targeting = form.notify_mode === 'silent' ? { any_of: [] } : (a.targeting ?? { any_of: [] })
  }

  function openCreateDialog() {
    editingAnnouncement.value = null
    resetForm()
    showEditDialog.value = true
  }

  function openEditDialog(row: Announcement) {
    editingAnnouncement.value = row
    fillFormFromAnnouncement(row)
    showEditDialog.value = true
  }

  function closeEdit() {
    showEditDialog.value = false
    editingAnnouncement.value = null
  }

  function buildCreatePayload() {
    const startsAt = parseDateTimeLocalInput(form.starts_at_str)
    const endsAt = parseDateTimeLocalInput(form.ends_at_str)

    return {
      title: form.title,
      content: form.content,
      status: form.status as any,
      notify_mode: form.notify_mode as any,
      targeting: form.targeting,
      starts_at: startsAt ?? undefined,
      ends_at: endsAt ?? undefined,
    }
  }

  function buildUpdatePayload(original: Announcement) {
    const payload: any = {}

    if (form.title !== original.title) payload.title = form.title
    if (form.content !== original.content) payload.content = form.content
    if (form.status !== original.status) payload.status = form.status
    if (form.notify_mode !== (original.notify_mode || 'silent')) payload.notify_mode = form.notify_mode

    // starts_at / ends_at: distinguish unchanged vs clear(0) vs set
    const originalStarts = original.starts_at
      ? Math.floor(new Date(original.starts_at).getTime() / 1000)
      : null
    const originalEnds = original.ends_at ? Math.floor(new Date(original.ends_at).getTime() / 1000) : null

    const newStarts = parseDateTimeLocalInput(form.starts_at_str)
    const newEnds = parseDateTimeLocalInput(form.ends_at_str)

    if (newStarts !== originalStarts) {
      payload.starts_at = newStarts === null ? 0 : newStarts
    }
    if (newEnds !== originalEnds) {
      payload.ends_at = newEnds === null ? 0 : newEnds
    }

    // targeting: do shallow compare by JSON
    if (JSON.stringify(form.targeting ?? {}) !== JSON.stringify(original.targeting ?? {})) {
      payload.targeting = form.targeting
    }

    return payload
  }

  async function handleSave() {
    // Frontend validation for targeting (to avoid ANNOUNCEMENT_INVALID_TARGET)
    const anyOf = form.targeting?.any_of ?? []
    if (anyOf.length > 50) {
      appStore.showError(t('admin.announcements.failedToCreate'))
      return
    }
    for (const g of anyOf) {
      const allOf = g?.all_of ?? []
      if (allOf.length > 50) {
        appStore.showError(t('admin.announcements.failedToCreate'))
        return
      }
    }

    saving.value = true
    try {
      if (!editingAnnouncement.value) {
        const payload = buildCreatePayload()
        await adminAPI.announcements.create(payload)
        appStore.showSuccess(t('common.success'))
        showEditDialog.value = false
        await loadAnnouncements()
        return
      }

      const original = editingAnnouncement.value
      const payload = buildUpdatePayload(original)
      await adminAPI.announcements.update(original.id, payload)
      appStore.showSuccess(t('common.success'))
      showEditDialog.value = false
      editingAnnouncement.value = null
      await loadAnnouncements()
    } catch (error: any) {
      console.error('Failed to save announcement:', error)
      appStore.showError(
        error.response?.data?.detail ||
          (editingAnnouncement.value
            ? t('admin.announcements.failedToUpdate')
            : t('admin.announcements.failedToCreate')),
      )
    } finally {
      saving.value = false
    }
  }

  // ===== Delete =====
  const showDeleteDialog = ref(false)
  const deletingAnnouncement = ref<Announcement | null>(null)

  function handleDelete(row: Announcement) {
    deletingAnnouncement.value = row
    showDeleteDialog.value = true
  }

  async function confirmDelete() {
    if (!deletingAnnouncement.value) return

    try {
      await adminAPI.announcements.delete(deletingAnnouncement.value.id)
      appStore.showSuccess(t('common.success'))
      showDeleteDialog.value = false
      deletingAnnouncement.value = null
      await loadAnnouncements()
    } catch (error: any) {
      console.error('Failed to delete announcement:', error)
      appStore.showError(error.response?.data?.detail || t('admin.announcements.failedToDelete'))
    }
  }

  // ===== Read status =====
  const showReadStatusDialog = ref(false)
  const readStatusAnnouncementId = ref<string | null>(null)
  const previewAnnouncement = ref<Announcement | null>(null)

  function openPreview(row: Announcement) {
    previewAnnouncement.value = row
  }

  function openReadStatus(row: Announcement) {
    readStatusAnnouncementId.value = row.id
    showReadStatusDialog.value = true
  }

  onMounted(async () => {
    await loadAnnouncements()
  })

  onUnmounted(() => {
    if (searchDebounceTimer) window.clearTimeout(searchDebounceTimer)
    currentController?.abort()
  })

  const $ = ui.bindings({
    loadAnnouncements,
    loading,
    t,
    openCreateDialog,
    handleSearch,
    searchQuery,
    statusFilterOptions,
    handleStatusChange,
    filters,
    columns,
    announcements,
    handleSort,
    formatDateTime,
    statusLabel,
    targetingSummary,
    openPreview,
    openReadStatus,
    openEditDialog,
    handleDelete,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    showEditDialog,
    isEditing,
    closeEdit,
    saving,
    handleSave,
    form,
    statusOptions,
    notifyModeOptions,
    handleNotifyModeChange,
    showDeleteDialog,
    confirmDelete,
    showReadStatusDialog,
    readStatusAnnouncementId,
    previewAnnouncement,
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
                      variant="outline" size="icon" disabled={$.loading} onClick={$.loadAnnouncements}
                      aria-label={$.t('common.refresh')} title={$.t('common.refresh')}
                    >
                      <Icon name="refresh" size="md" className={$.loading ? 'animate-spin' : ''} />
                    </LiquidButton>
                  }
                  {
                    <LiquidButton {...ui.props({ onClick: $.openCreateDialog, className: '' })}>
                      {
                        <Icon name="plus" size="md" />
                      }{' '}
                      {ui.text($.t('admin.announcements.createAnnouncement'))}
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
                      aria-label={$.t('admin.announcements.searchAnnouncements')}
                      placeholder={$.t('admin.announcements.searchAnnouncements')}
                      value={$.searchQuery}
                      onInput={$.handleSearch}
                      onChange={(event) => { $.searchQuery = event.currentTarget.value }}
                    />
                  </InputGroup>
                  <LiquidSelect
                    className="min-w-0 flex-[1_1_9rem] md:max-w-52"
                    label={$.t('admin.announcements.columns.status')}
                    options={$.statusFilterOptions}
                    value={$.filters.status}
                    onChange={(value) => {
                      $.filters.status = value
                      $.handleStatusChange()
                    }}
                  />
                </div>
              ),
              default: () => (
                <DataTable
                  {...ui.props({
                    columns: $.columns,
                    data: $.announcements,
                    loading: $.loading,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    onSort: $.handleSort,
                    slots: {
                      'cell-title': ({ value, row }: any) => (
                        <div className="max-w-72 space-y-1">
                          <div className="truncate font-semibold" title={value}>{ui.text(value)}</div>
                          <div className="truncate text-xs text-muted-foreground tabular-nums">
                            #{row.id} · {$.formatDateTime(row.created_at)}
                          </div>
                        </div>
                      ),
                      'cell-status': ({ value }: any) => (
                        <LiquidBadge
                          {...ui.props({
                            size: 'sm', variant: value === 'active' ? 'success' : value === 'draft' ? 'secondary' : 'warning',
                          })}
                        >
                          {ui.text($.statusLabel(value))}
                        </LiquidBadge>
                      ),
                      'cell-notify_mode': ({ row }: any) => (
                        <LiquidBadge
                          {...ui.props({
                            size: 'sm', variant: row.notify_mode === 'popup' ? 'warning' : row.notify_mode === 'banner' ? 'info' : 'secondary',
                          })}
                        >
                          {ui.text($.t(`admin.announcements.notifyModeLabels.${row.notify_mode}`))}
                        </LiquidBadge>
                      ),
                      'cell-targeting': ({ row }: any) => (
                        <span className="text-sm text-muted-foreground">
                          {ui.text(
                            $.targetingSummary(
                              row.notify_mode === 'silent'
                                ? {
                                    any_of: [],
                                  }
                                : row.targeting,
                            ),
                          )}
                        </span>
                      ),
                      'cell-timeRange': ({ row }: any) =>
                        row.notify_mode === 'silent' ? (
                          <span className="text-muted-foreground">{$.t('admin.announcements.timeNotApplicable')}</span>
                        ) : (
                          <div className="space-y-1 text-xs tabular-nums">
                            <div>
                              <span className="text-muted-foreground">{$.t('admin.announcements.form.startsAt')}: </span>
                              {row.starts_at ? $.formatDateTime(row.starts_at) : $.t('admin.announcements.timeImmediate')}
                            </div>
                            <div>
                              <span className="text-muted-foreground">{$.t('admin.announcements.form.endsAt')}: </span>
                              {row.ends_at ? $.formatDateTime(row.ends_at) : $.t('admin.announcements.timeNever')}
                            </div>
                          </div>
                        ),
                      'cell-created_at': ({ value }: any) => (
                        <span className="text-sm tabular-nums">
                          {ui.text($.formatDateTime(value))}
                        </span>
                      ),
                      'cell-actions': ({ row }: any) => (
                        <div className="inline-flex items-center gap-1">
                          {([
                            { icon: 'eye', label: $.t('admin.announcements.preview'), onClick: () => $.openPreview(row) },
                            { icon: 'chartBar', label: $.t('admin.announcements.readStatus'), onClick: () => $.openReadStatus(row) },
                            { icon: 'edit', label: $.t('common.edit'), onClick: () => $.openEditDialog(row) },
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
                      empty: () => (
                        <EmptyState
                          {...ui.props({
                            title: $.t('empty.noData'),
                            description: $.t('admin.announcements.createFirstAnnouncement'),
                            actionText: $.t('admin.announcements.createAnnouncement'),
                            onAction: $.openCreateDialog,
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
            show: $.showEditDialog,
            title: $.isEditing
              ? $.t('admin.announcements.editAnnouncement')
              : $.t('admin.announcements.createAnnouncement'),
            width: 'wide',
            onClose: $.closeEdit,
            slots: {
              footer: () => (
                <div className="views-admin-announcements-view__panel-10">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        onClick: $.closeEdit,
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
                        form: 'announcement-form',
                        disabled: $.saving,
                        className: '',
                      })}
                    >
                      {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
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
                id: 'announcement-form',
                onSubmit: ui.event(['prevent'], $.handleSave),
                className: 'views-admin-announcements-view__form',
              })}
            >
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.announcements.form.title'))}</label>}
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'text', className: 'input', required: true },
                        ui.control(
                          'input',
                          'text',
                          $.form.title,
                          ($next: any) => {
                            $.form.title = $next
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
                  {<label className="input-label">{ui.text($.t('admin.announcements.form.content'))}</label>}
                  {
                    <LiquidTextarea
                      {...ui.dom(
                        { rows: '6', className: 'input', required: true },
                        ui.control(
                          'textarea',
                          '',
                          $.form.content,
                          ($next: any) => {
                            $.form.content = $next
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
                <div className="views-admin-announcements-view__panel-9">
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.announcements.form.status'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.statusOptions,
                            modelValue: $.form.status,
                            onUpdateModelValue: ($next: any) => {
                              $.form.status = $next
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
                          {ui.text($.t('admin.announcements.form.notifyMode'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.notifyModeOptions,
                            onChange: $.handleNotifyModeChange,
                            modelValue: $.form.notify_mode,
                            onUpdateModelValue: ($next: any) => {
                              $.form.notify_mode = $next
                            },
                          })}
                        />
                      }
                      {
                        <p className="input-hint">
                          {ui.text($.t('admin.announcements.form.notifyModeHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {$.form.notify_mode !== 'silent' ? (
                <div className="views-admin-announcements-view__panel-9">
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.announcements.form.startsAt'))}
                        </label>
                      }
                      {
                        <DateTimePicker
                          {...ui.props({
                            type: 'datetime-local',
                            max: '9999-12-31T23:59',
                            className: 'input',
                            modelValue: $.form.starts_at_str,
                            onUpdateModelValue: ($next: any) => {
                              $.form.starts_at_str = $next
                            },
                          })}
                        />
                      }
                      {<p className="input-hint">{ui.text($.t('admin.announcements.form.startsAtHint'))}</p>}
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.announcements.form.endsAt'))}
                        </label>
                      }
                      {
                        <DateTimePicker
                          {...ui.props({
                            type: 'datetime-local',
                            max: '9999-12-31T23:59',
                            className: 'input',
                            modelValue: $.form.ends_at_str,
                            onUpdateModelValue: ($next: any) => {
                              $.form.ends_at_str = $next
                            },
                          })}
                        />
                      }
                      {<p className="input-hint">{ui.text($.t('admin.announcements.form.endsAtHint'))}</p>}
                    </div>
                  }
                </div>
              ) : null}
              {$.form.notify_mode !== 'silent' ? (
                <AnnouncementTargetingEditor
                  {...ui.props({
                    modelValue: $.form.targeting,
                    onUpdateModelValue: ($next: any) => {
                      $.form.targeting = $next
                    },
                  })}
                />
              ) : null}
            </form>
          }
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showDeleteDialog,
            title: $.t('admin.announcements.deleteAnnouncement'),
            message: $.t('admin.announcements.deleteConfirm'),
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
        <AnnouncementReadStatusDialog
          {...ui.props({
            show: $.showReadStatusDialog,
            announcementId: $.readStatusAnnouncementId,
            onClose: () => {
              $.showReadStatusDialog = false
            },
          })}
        />
      }
      {
        <AnnouncementPopup
          {...ui.props({
            announcement: $.previewAnnouncement,
            preview: true,
            onClose: () => {
              $.previewAnnouncement = null
            },
          })}
        />
      }
    </AppLayout>
  )
})
