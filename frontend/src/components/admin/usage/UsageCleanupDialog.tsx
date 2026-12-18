import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { ref, watch, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Pagination from '@/components/common/Pagination'
import UsageFilters from '@/components/admin/usage/UsageFilters'
import { adminUsageAPI } from '@/api/admin/usage'
import type {
  AdminUsageQueryParams,
  UsageCleanupTask,
  CreateUsageCleanupTaskRequest,
} from '@/api/admin/usage'
import { requestTypeToLegacyStream } from '@/utils/usageRequestType'

import * as ui from '@/ui/view'

export default ui.view(
  'UsageCleanupDialog',
  ['show', 'filters', 'startDate', 'endDate'],
  ['onClose'],
  ['show'],
  (ctx) => {
    interface Props {
      show: boolean
      filters: AdminUsageQueryParams
      startDate: string
      endDate: string
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.emit

    const { t } = useI18n()
    const appStore = useAppStore()

    const localFilters = ref<AdminUsageQueryParams>({})
    const localStartDate = ref('')
    const localEndDate = ref('')

    const tasks = ref<UsageCleanupTask[]>([])
    const tasksLoading = ref(false)
    const tasksPage = ref(1)
    const tasksPageSize = ref(5)
    const tasksTotal = ref(0)
    const submitting = ref(false)
    const confirmVisible = ref(false)
    const cancelConfirmVisible = ref(false)
    const canceling = ref(false)
    const cancelTarget = ref<UsageCleanupTask | null>(null)
    let pollTimer: number | null = null
    let taskRequestId = 0

    const noop = () => {}

    const resetFilters = () => {
      localFilters.value = { ...props.filters }
      localStartDate.value = props.startDate
      localEndDate.value = props.endDate
      localFilters.value.start_date = localStartDate.value
      localFilters.value.end_date = localEndDate.value
      tasksPage.value = 1
      tasksTotal.value = 0
    }

    const startPolling = () => {
      stopPolling()
      pollTimer = window.setInterval(() => {
        loadTasks()
      }, 10000)
    }

    const stopPolling = () => {
      if (pollTimer !== null) {
        window.clearInterval(pollTimer)
        pollTimer = null
      }
    }

    const handleClose = () => {
      taskRequestId++
      stopPolling()
      confirmVisible.value = false
      cancelConfirmVisible.value = false
      canceling.value = false
      cancelTarget.value = null
      submitting.value = false
      emit('close')
    }

    const statusLabel = (status: string) => {
      const map: Record<string, string> = {
        pending: t('admin.usage.cleanup.status.pending'),
        running: t('admin.usage.cleanup.status.running'),
        succeeded: t('admin.usage.cleanup.status.succeeded'),
        failed: t('admin.usage.cleanup.status.failed'),
        canceled: t('admin.usage.cleanup.status.canceled'),
      }
      return map[status] || status
    }

    const statusClass = (status: string) => {
      const map: Record<string, string> = {
        pending: 'components-admin-usage-usage-cleanup-dialog__state',
        running: 'components-admin-usage-usage-cleanup-dialog__state-2',
        succeeded: 'components-admin-usage-usage-cleanup-dialog__state-3',
        failed: 'components-admin-usage-usage-cleanup-dialog__state-4',
        canceled: 'components-admin-usage-usage-cleanup-dialog__state-5',
      }
      return map[status] || 'components-admin-usage-usage-cleanup-dialog__state-6'
    }

    const formatDateTime = (value?: string | null) => {
      if (!value) return '--'
      const date = new Date(value)
      if (Number.isNaN(date.getTime())) return value
      return formatDateWithOptions(date, undefined, undefined)
    }

    const formatRange = (task: UsageCleanupTask) => {
      const start = formatDateTime(task.filters.start_time)
      const end = formatDateTime(task.filters.end_time)
      return `${start} ~ ${end}`
    }

    const getUserTimezone = () => {
      try {
        return Intl.DateTimeFormat().resolvedOptions().timeZone
      } catch {
        return 'UTC'
      }
    }

    const loadTasks = async () => {
      if (!props.show) return
      const requestId = ++taskRequestId
      tasksLoading.value = true
      try {
        const res = await adminUsageAPI.listCleanupTasks({
          page: tasksPage.value,
          page_size: tasksPageSize.value,
        })
        if (requestId !== taskRequestId) return
        tasks.value = res.items || []
        tasksTotal.value = res.total || 0
        if (res.page) {
          tasksPage.value = res.page
        }
        if (res.page_size) {
          tasksPageSize.value = res.page_size
        }
      } catch (error) {
        if (requestId !== taskRequestId) return
        console.error('Failed to load cleanup tasks:', error)
        appStore.showError(t('admin.usage.cleanup.loadFailed'))
      } finally {
        if (requestId === taskRequestId) tasksLoading.value = false
      }
    }

    const handleTaskPageChange = (page: number) => {
      tasksPage.value = page
      loadTasks()
    }

    const handleTaskPageSizeChange = (size: number) => {
      if (!Number.isFinite(size) || size <= 0) return
      tasksPageSize.value = size
      tasksPage.value = 1
      loadTasks()
    }

    const openConfirm = () => {
      confirmVisible.value = true
    }

    const canCancel = (task: UsageCleanupTask) => {
      return task.status === 'pending' || task.status === 'running'
    }

    const openCancelConfirm = (task: UsageCleanupTask) => {
      cancelTarget.value = task
      cancelConfirmVisible.value = true
    }

    const buildPayload = (): CreateUsageCleanupTaskRequest | null => {
      if (!localStartDate.value || !localEndDate.value) {
        appStore.showError(t('admin.usage.cleanup.missingRange'))
        return null
      }

      const payload: CreateUsageCleanupTaskRequest = {
        start_date: localStartDate.value,
        end_date: localEndDate.value,
        timezone: getUserTimezone(),
      }

      if (localFilters.value.user_id) {
        payload.user_id = localFilters.value.user_id
      }
      if (localFilters.value.api_key_id) {
        payload.api_key_id = localFilters.value.api_key_id
      }
      if (localFilters.value.account_id) {
        payload.account_id = localFilters.value.account_id
      }
      if (localFilters.value.group_id) {
        payload.group_id = localFilters.value.group_id
      }
      if (localFilters.value.model) {
        payload.model = localFilters.value.model
      }
      if (localFilters.value.request_type) {
        payload.request_type = localFilters.value.request_type
        const legacyStream = requestTypeToLegacyStream(localFilters.value.request_type)
        if (legacyStream !== null && legacyStream !== undefined) {
          payload.stream = legacyStream
        }
      } else if (localFilters.value.stream !== null && localFilters.value.stream !== undefined) {
        payload.stream = localFilters.value.stream
      }
      if (localFilters.value.billing_type !== null && localFilters.value.billing_type !== undefined) {
        payload.billing_type = localFilters.value.billing_type
      }

      return payload
    }

    const submitCleanup = async () => {
      const payload = buildPayload()
      if (!payload) {
        confirmVisible.value = false
        return
      }
      submitting.value = true
      confirmVisible.value = false
      try {
        await adminUsageAPI.createCleanupTask(payload)
        appStore.showSuccess(t('admin.usage.cleanup.submitSuccess'))
        loadTasks()
      } catch (error) {
        console.error('Failed to create cleanup task:', error)
        appStore.showError(t('admin.usage.cleanup.submitFailed'))
      } finally {
        submitting.value = false
      }
    }

    const cancelTask = async () => {
      const task = cancelTarget.value
      if (!task) {
        cancelConfirmVisible.value = false
        return
      }
      canceling.value = true
      cancelConfirmVisible.value = false
      try {
        await adminUsageAPI.cancelCleanupTask(task.id)
        appStore.showSuccess(t('admin.usage.cleanup.cancelSuccess'))
        loadTasks()
      } catch (error) {
        console.error('Failed to cancel cleanup task:', error)
        appStore.showError(t('admin.usage.cleanup.cancelFailed'))
      } finally {
        canceling.value = false
        cancelTarget.value = null
      }
    }

    watch(
      () => props.show,
      (show) => {
        if (show) {
          resetFilters()
          loadTasks()
          startPolling()
        } else {
          taskRequestId++
          stopPolling()
        }
      },
    )

    onUnmounted(() => {
      taskRequestId++
      stopPolling()
    })

    const $ = ui.bindings({
      t,
      handleClose,
      submitting,
      openConfirm,
      noop,
      localFilters,
      localStartDate,
      localEndDate,
      loadTasks,
      tasksLoading,
      tasks,
      statusClass,
      statusLabel,
      openCancelConfirm,
      canCancel,
      formatDateTime,
      formatRange,
      tasksTotal,
      tasksPage,
      tasksPageSize,
      handleTaskPageChange,
      handleTaskPageSizeChange,
      confirmVisible,
      submitCleanup,
      cancelConfirmVisible,
      cancelTask,
    })
    return () => (
      <>
        {
          <BaseDialog
            {...ui.props({
              show: ctx.props.show,
              title: $.t('admin.usage.cleanup.title'),
              width: 'wide',
              onClose: $.handleClose,
              slots: {
                footer: () => (
                  <div className="components-admin-usage-usage-cleanup-dialog__panel-13">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          type: 'button',
                          className: 'btn btn-secondary',
                          onClick: $.handleClose,
                        })}
                      >
                        {ui.text($.t('common.cancel'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'destructive',
                          type: 'button',
                          className: 'btn btn-danger',
                          disabled: $.submitting,
                          onClick: $.openConfirm,
                        })}
                      >
                        {ui.text(
                          $.submitting
                            ? $.t('admin.usage.cleanup.submitting')
                            : $.t('admin.usage.cleanup.submit'),
                        )}
                      </LiquidButton>
                    }
                  </div>
                ),
              },
            })}
          >
            {
              <div className="components-admin-usage-usage-cleanup-dialog__panel">
                {
                  <UsageFilters
                    {...ui.props({
                      exporting: false,
                      showActions: false,
                      onChange: $.noop,
                      modelValue: $.localFilters,
                      onUpdateModelValue: ($next: any) => {
                        $.localFilters = $next
                      },
                      startDate: $.localStartDate,
                      onUpdateStartDate: ($next: any) => {
                        $.localStartDate = $next
                      },
                      endDate: $.localEndDate,
                      onUpdateEndDate: ($next: any) => {
                        $.localEndDate = $next
                      },
                    })}
                  />
                }
                {
                  <div className="components-admin-usage-usage-cleanup-dialog__panel-2">
                    {ui.text($.t('admin.usage.cleanup.warning'))}
                  </div>
                }
                {
                  <div className="components-admin-usage-usage-cleanup-dialog__panel-3">
                    {
                      <div className="components-admin-usage-usage-cleanup-dialog__panel-4">
                        {
                          <h4 className="components-admin-usage-usage-cleanup-dialog__heading">
                            {ui.text($.t('admin.usage.cleanup.recentTasks'))}
                          </h4>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              size: 'sm',
                              type: 'button',
                              className: 'btn btn-ghost btn-sm',
                              onClick: $.loadTasks,
                            })}
                          >
                            {ui.text($.t('common.refresh'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {
                      <div className="components-admin-usage-usage-cleanup-dialog__panel-5">
                        {$.tasksLoading ? (
                          <div className="components-admin-usage-usage-cleanup-dialog__panel-6">
                            {ui.text($.t('admin.usage.cleanup.loadingTasks'))}
                          </div>
                        ) : $.tasks.length === 0 ? (
                          <div className="components-admin-usage-usage-cleanup-dialog__panel-6">
                            {ui.text($.t('admin.usage.cleanup.noTasks'))}
                          </div>
                        ) : (
                          <div className="components-admin-usage-usage-cleanup-dialog__panel-7">
                            {ui.list($.tasks, (task) => (
                              <div
                                key={task.id}
                                className="components-admin-usage-usage-cleanup-dialog__panel-8"
                              >
                                {
                                  <div className="components-admin-usage-usage-cleanup-dialog__panel-9">
                                    {
                                      <div className="components-admin-usage-usage-cleanup-dialog__panel-10">
                                        {
                                          <span
                                            {...ui.dom({
                                              className: [
                                                $.statusClass(task.status),
                                                'components-admin-usage-usage-cleanup-dialog__text',
                                              ],
                                            })}
                                          >
                                            {ui.text($.statusLabel(task.status))}
                                          </span>
                                        }
                                        {
                                          <span className="components-admin-usage-usage-cleanup-dialog__text-2">
                                            {'#'}
                                            {ui.text(task.id)}
                                          </span>
                                        }
                                        {$.canCancel(task) ? (
                                          <LiquidButton
                                            {...ui.props({
                                              variant: 'ghost',
                                              type: 'button',
                                              className:
                                                'components-admin-usage-usage-cleanup-dialog__action btn btn-ghost btn-xs',
                                              onClick: () => {
                                                $.openCancelConfirm(task)
                                              },
                                            })}
                                          >
                                            {ui.text($.t('admin.usage.cleanup.cancel'))}
                                          </LiquidButton>
                                        ) : null}
                                      </div>
                                    }
                                    {
                                      <div className="components-admin-usage-usage-cleanup-dialog__text-2">
                                        {ui.text($.formatDateTime(task.created_at))}
                                      </div>
                                    }
                                  </div>
                                }
                                {
                                  <div className="components-admin-usage-usage-cleanup-dialog__panel-11">
                                    {
                                      <span>
                                        {ui.text($.t('admin.usage.cleanup.range'))}
                                        {': '}
                                        {ui.text($.formatRange(task))}
                                      </span>
                                    }
                                    {
                                      <span>
                                        {ui.text($.t('admin.usage.cleanup.deletedRows'))}
                                        {': '}
                                        {ui.text(task.deleted_rows.toLocaleString())}
                                      </span>
                                    }
                                  </div>
                                }
                                {task.error_message ? (
                                  <div className="components-admin-usage-usage-cleanup-dialog__panel-12">
                                    {ui.text(task.error_message)}
                                  </div>
                                ) : null}
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    }
                    {$.tasksTotal > $.tasksPageSize ? (
                      <Pagination
                        {...ui.props({
                          className: 'components-admin-usage-usage-cleanup-dialog__pagination',
                          total: $.tasksTotal,
                          page: $.tasksPage,
                          pageSize: $.tasksPageSize,
                          pageSizeOptions: [5],
                          showPageSizeSelector: false,
                          showJump: true,
                          onUpdatePage: $.handleTaskPageChange,
                          onUpdatePageSize: $.handleTaskPageSizeChange,
                        })}
                      />
                    ) : null}
                  </div>
                }
              </div>
            }
          </BaseDialog>
        }
        {
          <ConfirmDialog
            {...ui.props({
              show: $.confirmVisible,
              title: $.t('admin.usage.cleanup.confirmTitle'),
              message: $.t('admin.usage.cleanup.confirmMessage'),
              confirmText: $.t('admin.usage.cleanup.confirmSubmit'),
              danger: true,
              onConfirm: $.submitCleanup,
              onCancel: () => {
                $.confirmVisible = false
              },
            })}
          />
        }
        {
          <ConfirmDialog
            {...ui.props({
              show: $.cancelConfirmVisible,
              title: $.t('admin.usage.cleanup.cancelConfirmTitle'),
              message: $.t('admin.usage.cleanup.cancelConfirmMessage'),
              confirmText: $.t('admin.usage.cleanup.cancelConfirm'),
              danger: true,
              onConfirm: $.cancelTask,
              onCancel: () => {
                $.cancelConfirmVisible = false
              },
            })}
          />
        }
      </>
    )
  },
)
