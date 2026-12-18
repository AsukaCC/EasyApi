import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, defineComponent, h, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import { useAppStore } from '@/stores/app'
import { extractApiErrorCode, extractApiErrorMessage } from '@/utils/apiError'
import RuntimeOverview from './components/RuntimeOverview'
import EndpointPool from './components/EndpointPool'
import PolicyPanel from './components/PolicyPanel'
import EventWorkspace from './components/EventWorkspace'
import EventDetailDialog from './components/EventDetailDialog'
import FilterDeleteDialog from './components/FilterDeleteDialog'
import promptAuditAPI from './api'
import type {
  PromptAuditDraft,
  PromptAuditEndpointDraft,
  PromptAuditEvent,
  PromptAuditGroup,
  PromptAuditRuntime,
  PromptDeletePreview,
  PromptEventFilters,
  PromptEventPage,
  PromptLoadErrors,
  PromptProbeResult,
} from './types'
import {
  buildUpdateRequest,
  cloneData,
  configToDraft,
  draftFingerprint,
  emptyEventFilters,
} from './viewModel'

import * as ui from '@/ui/view'

export default ui.view('PromptAuditView', [], ['onUpdateModelValue'], [], (_ctx) => {
  const { t, locale } = useI18n()
  const appStore = useAppStore()
  type PromptAuditPageTab = 'config' | 'events'
  const activeTab = ref<PromptAuditPageTab>('events')
  const pageTabs = computed(() => [
    { id: 'events' as const, label: t('admin.promptAudit.tabs.events') },
    { id: 'config' as const, label: t('admin.promptAudit.tabs.config') },
  ])
  const serverConfig = ref<PromptAuditDraft | null>(null)
  const draft = ref<PromptAuditDraft | null>(null)
  const runtime = ref<PromptAuditRuntime | null>(null)
  const groups = ref<PromptAuditGroup[]>([])
  const events = reactive<PromptEventPage>({ items: [], total: 0, page: 1, page_size: 20, pages: 0 })
  const filters = ref<PromptEventFilters>(emptyEventFilters())
  const appliedFilters = ref<PromptEventFilters>(emptyEventFilters())
  const selectedEventIds = ref<string[]>([])
  const activeEvent = ref<PromptAuditEvent | null>(null)
  const showEventDetail = ref(false)
  const probeResults = reactive<Record<string, PromptProbeResult>>({})
  const probingIds = ref<string[]>([])
  const showFilterDelete = ref(false)
  const deletePreview = ref<PromptDeletePreview | null>(null)
  const deletePreviewFilters = ref<PromptEventFilters | null>(null)
  const showBlockingConfirmation = ref(false)
  const deleteRequest = reactive<{ mode: '' | 'single' | 'batch'; ids: string[] }>({ mode: '', ids: [] })
  const loading = reactive({
    config: false,
    runtime: false,
    groups: false,
    events: false,
    saving: false,
    detail: false,
    deleting: false,
    previewing: false,
  })
  const loadErrors = reactive<PromptLoadErrors>({ config: '', runtime: '', groups: '', events: '' })
  const dirty = computed(() => draftFingerprint(draft.value) !== draftFingerprint(serverConfig.value))

  const SaveToggle = defineComponent({
    inheritAttrs: false,
    props: {
      label: { type: String, required: true },
      modelValue: { type: Boolean, required: true },
      disabled: { type: Boolean, default: false },
    },
    emits: ['update:modelValue'],
    setup(props, { emit, attrs }) {
      return () =>
        h(
          'label',
          {
            class: [
              'features-prompt-audit-prompt-audit-view__state',
              props.disabled ? 'features-prompt-audit-prompt-audit-view__state-2' : 'cursor-pointer',
            ],
          },
          [
            h(
              'button',
              {
                ...attrs,
                type: 'button',
                role: 'switch',
                'aria-checked': props.modelValue,
                'aria-label': props.label,
                disabled: props.disabled,
                class: [
                  'features-prompt-audit-prompt-audit-view__state-3',
                  props.modelValue ? 'toggle-track--on' : 'features-prompt-audit-prompt-audit-view__state-4',
                  props.disabled ? 'cursor-not-allowed' : 'cursor-pointer',
                ],
                onClick: (event: MouseEvent) => {
                  event.preventDefault()
                  if (!props.disabled) emit('update:modelValue', !props.modelValue)
                },
              },
              [
                h('span', {
                  class: [
                    'features-prompt-audit-prompt-audit-view__state-5',
                    props.modelValue ? 'toggle-thumb--on' : 'toggle-thumb--off',
                  ],
                }),
              ],
            ),
            h('span', { class: 'features-prompt-audit-prompt-audit-view__render' }, props.label),
          ],
        )
    },
  })

  function errorMessage(error: unknown, fallbackKey: string): string {
    const code = extractApiErrorCode(error)
    if (code) {
      const key = `admin.promptAudit.errors.${code}`
      const translated = t(key)
      if (translated !== key) return translated
    }
    return extractApiErrorMessage(error, t(fallbackKey))
  }

  async function loadConfig() {
    loading.config = true
    loadErrors.config = ''
    try {
      const config = await promptAuditAPI.getConfig()
      serverConfig.value = configToDraft(config)
      draft.value = configToDraft(config)
    } catch (error) {
      loadErrors.config = errorMessage(error, 'admin.promptAudit.errors.loadConfig')
    } finally {
      loading.config = false
    }
  }
  async function loadRuntime() {
    loading.runtime = true
    loadErrors.runtime = ''
    try {
      runtime.value = await promptAuditAPI.getRuntime()
    } catch (error) {
      loadErrors.runtime = errorMessage(error, 'admin.promptAudit.errors.loadRuntime')
    } finally {
      loading.runtime = false
    }
  }
  async function loadGroups() {
    loading.groups = true
    loadErrors.groups = ''
    try {
      groups.value = await promptAuditAPI.listGroups()
    } catch (error) {
      loadErrors.groups = errorMessage(error, 'admin.promptAudit.errors.loadGroups')
    } finally {
      loading.groups = false
    }
  }
  async function loadEvents() {
    loading.events = true
    loadErrors.events = ''
    try {
      const result = await promptAuditAPI.listEvents(appliedFilters.value, events.page, events.page_size)
      Object.assign(events, result)
      selectedEventIds.value = []
    } catch (error) {
      loadErrors.events = errorMessage(error, 'admin.promptAudit.errors.loadEvents')
    } finally {
      loading.events = false
    }
  }
  async function loadInitial() {
    await Promise.allSettled([loadConfig(), loadRuntime(), loadGroups(), loadEvents()])
  }

  function replaceDraft(value: PromptAuditDraft) {
    draft.value = cloneData(value)
  }
  function updateEndpoints(value: PromptAuditEndpointDraft[]) {
    if (!draft.value) return
    replaceDraft({ ...draft.value, endpoints: value })
  }
  function setEnabled(value: boolean) {
    if (!draft.value) return
    replaceDraft({
      ...draft.value,
      enabled: value,
      blocking_enabled: value ? draft.value.blocking_enabled : false,
    })
  }
  function setBlocking(value: boolean) {
    if (!draft.value || !draft.value.enabled) return
    if (value && !draft.value.blocking_enabled) {
      showBlockingConfirmation.value = true
      return
    }
    replaceDraft({ ...draft.value, blocking_enabled: value })
  }
  function confirmBlocking() {
    showBlockingConfirmation.value = false
    if (draft.value) replaceDraft({ ...draft.value, blocking_enabled: true })
  }
  function resetDraft() {
    if (serverConfig.value) draft.value = cloneData(serverConfig.value)
  }
  async function saveConfig() {
    if (!draft.value || !dirty.value) return
    loading.saving = true
    try {
      const saved = await promptAuditAPI.updateConfig(buildUpdateRequest(draft.value))
      serverConfig.value = configToDraft(saved)
      draft.value = configToDraft(saved)
      appStore.showSuccess(t('admin.promptAudit.messages.saved'))
      await loadRuntime()
    } catch (error) {
      const code = extractApiErrorCode(error)
      appStore.showError(
        errorMessage(
          error,
          code === 'prompt_audit_config_conflict'
            ? 'admin.promptAudit.errors.prompt_audit_config_conflict'
            : 'admin.promptAudit.errors.saveConfig',
        ),
      )
    } finally {
      loading.saving = false
    }
  }
  async function runProbe(endpoint: PromptAuditEndpointDraft) {
    if (probingIds.value.includes(endpoint.id)) return
    probingIds.value = [...probingIds.value, endpoint.id]
    try {
      const result = await promptAuditAPI.probeEndpoint(endpoint)
      probeResults[endpoint.id] = result
      if (result.ok) appStore.showSuccess(t('admin.promptAudit.messages.probeSucceeded'))
      else appStore.showError(`${result.error_code || result.status}: ${result.message}`)
    } catch (error) {
      appStore.showError(errorMessage(error, 'admin.promptAudit.errors.probe'))
    } finally {
      probingIds.value = probingIds.value.filter((id) => id !== endpoint.id)
    }
  }

  function handleFiltersChanged(value: PromptEventFilters) {
    filters.value = cloneData(value)
    clearDeletePreview()
  }
  function applyEventFilters(value: PromptEventFilters) {
    filters.value = cloneData(value)
    appliedFilters.value = cloneData(value)
    events.page = 1
    clearDeletePreview()
    void loadEvents()
  }
  function changePage(value: number) {
    events.page = value
    void loadEvents()
  }
  function changePageSize(value: number) {
    events.page_size = value
    events.page = 1
    void loadEvents()
  }
  async function openEvent(id: string) {
    showEventDetail.value = true
    loading.detail = true
    activeEvent.value = null
    try {
      activeEvent.value = await promptAuditAPI.getEvent(id)
    } catch (error) {
      appStore.showError(errorMessage(error, 'admin.promptAudit.errors.loadDetail'))
      showEventDetail.value = false
    } finally {
      loading.detail = false
    }
  }
  function closeEventDetail() {
    showEventDetail.value = false
    activeEvent.value = null
  }
  function requestSingleDelete(id: string) {
    deleteRequest.mode = 'single'
    deleteRequest.ids = [id]
  }
  function requestBatchDelete() {
    if (selectedEventIds.value.length) {
      deleteRequest.mode = 'batch'
      deleteRequest.ids = [...selectedEventIds.value]
    }
  }
  function clearDeleteRequest() {
    deleteRequest.mode = ''
    deleteRequest.ids = []
  }
  async function confirmIDDelete() {
    const mode = deleteRequest.mode
    const ids = [...deleteRequest.ids]
    clearDeleteRequest()
    if (!mode || ids.length === 0) return
    loading.deleting = true
    try {
      const result =
        mode === 'single'
          ? await promptAuditAPI.deleteEvent(ids[0])
          : await promptAuditAPI.batchDeleteEvents(ids)
      appStore.showSuccess(t('admin.promptAudit.messages.deleted', { count: result.deleted_events }))
      await Promise.allSettled([loadEvents(), loadRuntime()])
    } catch (error) {
      appStore.showError(errorMessage(error, 'admin.promptAudit.errors.delete'))
    } finally {
      loading.deleting = false
    }
  }
  function clearDeletePreview() {
    deletePreview.value = null
    deletePreviewFilters.value = null
  }
  function requestFilterDeletePreview() {
    clearDeletePreview()
    showFilterDelete.value = true
  }
  function closeFilterDelete() {
    showFilterDelete.value = false
    clearDeletePreview()
  }
  async function runFilterDeletePreview(value: PromptEventFilters) {
    loading.previewing = true
    try {
      deletePreview.value = await promptAuditAPI.previewDelete(value)
      deletePreviewFilters.value = cloneData(value)
    } catch (error) {
      clearDeletePreview()
      appStore.showError(errorMessage(error, 'admin.promptAudit.errors.previewDelete'))
    } finally {
      loading.previewing = false
    }
  }
  async function confirmFilterDelete(filters?: PromptEventFilters) {
    if (loading.deleting) return
    loading.deleting = true
    try {
      let preview = deletePreview.value
      let previewFilters = deletePreviewFilters.value ? cloneData(deletePreviewFilters.value) : null
      // One-click path: no fresh preview (never requested, or cleared by a
      // criteria change) — mint the confirmation token on the fly from the
      // criteria the dialog just emitted, then delete in the same action.
      if ((!preview || !previewFilters) && filters) {
        preview = await promptAuditAPI.previewDelete(filters)
        previewFilters = cloneData(filters)
      }
      if (!preview || !previewFilters) return
      const result = await promptAuditAPI.deleteEventsByFilter(previewFilters, preview)
      closeFilterDelete()
      appStore.showSuccess(t('admin.promptAudit.messages.deleted', { count: result.deleted_events }))
      await Promise.allSettled([loadEvents(), loadRuntime()])
    } catch (error) {
      clearDeletePreview()
      appStore.showError(errorMessage(error, 'admin.promptAudit.errors.deleteConfirmation'))
    } finally {
      loading.deleting = false
    }
  }
  function formatDate(value: string): string {
    return formatDateWithOptions(new Date(value), { dateStyle: 'medium', timeStyle: 'medium' }, locale.value)
  }

  onMounted(loadInitial)

  const $ = ui.bindings({
    activeTab,
    draft,
    t,
    formatDate,
    loadErrors,
    loadConfig,
    pageTabs,
    runtime,
    loading,
    loadRuntime,
    probeResults,
    probingIds,
    updateEndpoints,
    runProbe,
    groups,
    replaceDraft,
    events,
    filters,
    selectedEventIds,
    handleFiltersChanged,
    applyEventFilters,
    changePage,
    changePageSize,
    openEvent,
    requestSingleDelete,
    requestBatchDelete,
    requestFilterDeletePreview,
    setEnabled,
    setBlocking,
    dirty,
    resetDraft,
    saveConfig,
    showBlockingConfirmation,
    confirmBlocking,
    deleteRequest,
    confirmIDDelete,
    clearDeleteRequest,
    showFilterDelete,
    deletePreview,
    closeFilterDelete,
    runFilterDeletePreview,
    confirmFilterDelete,
    clearDeletePreview,
    showEventDetail,
    activeEvent,
    closeEventDetail,
  })
  return () => (
    <AppLayout>
      {
        <div
          {...ui.dom({
            className: [
              'features-prompt-audit-prompt-audit-view__panel',
              $.activeTab === 'config' && $.draft
                ? 'prompt-audit-view--draft-open'
                : 'features-prompt-audit-prompt-audit-view__panel-12',
            ],
          })}
        >
          {
            <header className="features-prompt-audit-prompt-audit-view__header">
              {
                <div>
                  {
                    <p className="features-prompt-audit-prompt-audit-view__description">
                      {ui.text($.t('nav.securityAudit'))}
                    </p>
                  }
                  {
                    <p className="features-prompt-audit-prompt-audit-view__description-2">
                      {ui.text($.t('admin.promptAudit.description'))}
                    </p>
                  }
                </div>
              }
              {$.draft ? (
                <div className="features-prompt-audit-prompt-audit-view__panel-2">
                  {
                    <p>
                      {ui.text(
                        $.t('admin.promptAudit.configVersion', {
                          version: $.draft.config_version,
                        }),
                      )}
                    </p>
                  }
                  {$.draft.updated_at ? (
                    <p className="features-prompt-audit-prompt-audit-view__description-3">
                      {ui.text($.formatDate($.draft.updated_at))}
                    </p>
                  ) : null}
                </div>
              ) : null}
            </header>
          }
          {$.loadErrors.config && !$.draft ? (
            <div role="alert" className="features-prompt-audit-prompt-audit-view__panel-3">
              {
                <p className="features-prompt-audit-prompt-audit-view__description-4">
                  {ui.text($.loadErrors.config)}
                </p>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: 'features-prompt-audit-prompt-audit-view__action btn btn-secondary btn-sm',
                    onClick: $.loadConfig,
                  })}
                >
                  {ui.text($.t('admin.promptAudit.actions.retry'))}
                </LiquidButton>
              }
            </div>
          ) : (
            <>
              {
                <div
                  {...ui.dom({
                    className: 'features-prompt-audit-prompt-audit-view__panel-4',
                    role: 'tablist',
                    'aria-label': $.t('admin.promptAudit.title'),
                  })}
                >
                  {
                    <div className="features-prompt-audit-prompt-audit-view__panel-5 tabs">
                      {ui.list($.pageTabs, (tab) => (
                        <button
                          key={tab.id}
                          {...ui.dom({
                            type: 'button',
                            role: 'tab',
                            className: [
                              'features-prompt-audit-prompt-audit-view__action-2',
                              {
                                'tab-active': $.activeTab === tab.id,
                              },
                            ],
                            'aria-selected': $.activeTab === tab.id,
                            'data-test': `tab-${tab.id}`,
                            onClick: () => {
                              $.activeTab = tab.id
                            },
                          })}
                        >
                          {ui.text(tab.label)}
                        </button>
                      ))}
                    </div>
                  }
                </div>
              }
              {
                <main className="features-prompt-audit-prompt-audit-view__main card">
                  {
                    <div
                      {...ui.dom({ hidden: !($.activeTab === 'config'), 'data-test': 'tab-panel-config' })}
                    >
                      {
                        <RuntimeOverview
                          {...ui.props({
                            runtime: $.runtime,
                            loading: $.loading.runtime,
                            error: $.loadErrors.runtime,
                            onRefresh: $.loadRuntime,
                          })}
                        />
                      }
                      {$.draft ? (
                        <>
                          {
                            <EndpointPool
                              {...ui.props({
                                endpoints: $.draft.endpoints,
                                probeResults: $.probeResults,
                                probingIds: $.probingIds,
                                onUpdateEndpoints: $.updateEndpoints,
                                onProbe: $.runProbe,
                              })}
                            />
                          }
                          {$.loadErrors.groups ? (
                            <div role="alert" className="features-prompt-audit-prompt-audit-view__panel-6">
                              {ui.text($.loadErrors.groups)}
                            </div>
                          ) : null}
                          {
                            <PolicyPanel
                              {...ui.props({
                                draft: $.draft,
                                groups: $.groups,
                                onUpdateDraft: $.replaceDraft,
                              })}
                            />
                          }
                        </>
                      ) : null}
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({ hidden: !($.activeTab === 'events'), 'data-test': 'tab-panel-events' })}
                    >
                      {$.draft?.enabled && !$.draft.store_pass_events ? (
                        <div
                          data-test="pass-events-disabled-notice"
                          role="status"
                          className="features-prompt-audit-prompt-audit-view__panel-7"
                        >
                          {<span>{ui.text($.t('admin.promptAudit.events.passEventsDisabled'))}</span>}
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                size: 'sm',
                                type: 'button',
                                className: 'btn btn-secondary btn-sm',
                                onClick: () => {
                                  $.activeTab = 'config'
                                },
                              })}
                            >
                              {ui.text($.t('admin.promptAudit.events.openConfiguration'))}
                            </LiquidButton>
                          }
                        </div>
                      ) : null}
                      {
                        <EventWorkspace
                          {...ui.props({
                            events: $.events.items,
                            total: $.events.total,
                            page: $.events.page,
                            pageSize: $.events.page_size,
                            filters: $.filters,
                            selectedIds: $.selectedEventIds,
                            loading: $.loading.events,
                            error: $.loadErrors.events,
                            onFiltersChange: $.handleFiltersChanged,
                            onSearch: $.applyEventFilters,
                            onSelection: ($event: any) => {
                              $.selectedEventIds = $event
                            },
                            onPage: $.changePage,
                            onPageSize: $.changePageSize,
                            onView: $.openEvent,
                            onDelete: $.requestSingleDelete,
                            onBatchDelete: $.requestBatchDelete,
                            onPreviewDelete: $.requestFilterDeletePreview,
                          })}
                        />
                      }
                    </div>
                  }
                </main>
              }
            </>
          )}
        </div>
      }
      {$.draft && $.activeTab === 'config' ? (
        <div className="features-prompt-audit-prompt-audit-view__panel-8">
          {
            <div className="features-prompt-audit-prompt-audit-view__panel-9">
              {
                <div className="features-prompt-audit-prompt-audit-view__panel-10">
                  {
                    <SaveToggle
                      {...ui.props({
                        label: $.t('admin.promptAudit.saveBar.enabled'),
                        modelValue: $.draft.enabled,
                        'data-test': 'enabled-toggle',
                        onUpdateModelValue: $.setEnabled,
                      })}
                    />
                  }
                  {
                    <SaveToggle
                      {...ui.props({
                        label: $.t('admin.promptAudit.saveBar.blocking'),
                        modelValue: $.draft.blocking_enabled,
                        disabled: !$.draft.enabled,
                        'data-test': 'blocking-toggle',
                        onUpdateModelValue: $.setBlocking,
                      })}
                    />
                  }
                  {
                    <SaveToggle
                      {...ui.props({
                        label: $.t('admin.promptAudit.saveBar.blockingLatestTurnOnly'),
                        modelValue: $.draft.blocking_latest_turn_only,
                        disabled: !$.draft.enabled || !$.draft.blocking_enabled,
                        'data-test': 'blocking-latest-turn-only-toggle',
                        onUpdateModelValue: ($event: any) => {
                          $.replaceDraft({
                            ...$.draft!,
                            blocking_latest_turn_only: $event,
                          })
                        },
                      })}
                    />
                  }
                  {
                    <SaveToggle
                      {...ui.props({
                        label: $.t('admin.promptAudit.saveBar.storePass'),
                        modelValue: $.draft.store_pass_events,
                        'data-test': 'store-pass-toggle',
                        onUpdateModelValue: ($event: any) => {
                          $.replaceDraft({
                            ...$.draft!,
                            store_pass_events: $event,
                          })
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div className="features-prompt-audit-prompt-audit-view__panel-11">
                  {
                    <span
                      {...ui.dom({
                        className: [
                          'features-prompt-audit-prompt-audit-view__text',
                          $.dirty
                            ? 'features-prompt-audit-prompt-audit-view__text-2'
                            : 'features-prompt-audit-prompt-audit-view__text-3',
                        ],
                      })}
                    >
                      {ui.text(
                        $.dirty
                          ? $.t('admin.promptAudit.saveBar.dirty')
                          : $.t('admin.promptAudit.saveBar.synced'),
                      )}
                    </span>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        disabled: !$.dirty || $.loading.saving,
                        onClick: $.resetDraft,
                      })}
                    >
                      {ui.text($.t('common.reset'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'button',
                        className: 'btn btn-primary',
                        disabled: !$.dirty || $.loading.saving,
                        'data-test': 'save-config',
                        onClick: $.saveConfig,
                      })}
                    >
                      {ui.text($.loading.saving ? $.t('common.saving') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          }
        </div>
      ) : null}
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showBlockingConfirmation,
            title: $.t('admin.promptAudit.blockingConfirm.title'),
            message: $.t('admin.promptAudit.blockingConfirm.message'),
            confirmText: $.t('admin.promptAudit.blockingConfirm.confirm'),
            danger: true,
            onConfirm: $.confirmBlocking,
            onCancel: () => {
              $.showBlockingConfirmation = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.deleteRequest.mode !== '',
            title: $.t('admin.promptAudit.events.deleteConfirmTitle'),
            message: $.t('admin.promptAudit.events.deleteConfirmMessage', {
              count: $.deleteRequest.ids.length,
            }),
            confirmText: $.t('common.delete'),
            danger: true,
            onConfirm: $.confirmIDDelete,
            onCancel: $.clearDeleteRequest,
          })}
        />
      }
      {
        <FilterDeleteDialog
          {...ui.props({
            show: $.showFilterDelete,
            initialFilters: $.filters,
            preview: $.deletePreview,
            previewing: $.loading.previewing,
            deleting: $.loading.deleting,
            onClose: $.closeFilterDelete,
            onPreview: $.runFilterDeletePreview,
            onConfirm: $.confirmFilterDelete,
            onCriteriaChange: $.clearDeletePreview,
          })}
        />
      }
      {
        <EventDetailDialog
          {...ui.props({
            show: $.showEventDetail,
            event: $.activeEvent,
            loading: $.loading.detail,
            onClose: $.closeEventDetail,
          })}
        />
      }
    </AppLayout>
  )
})
