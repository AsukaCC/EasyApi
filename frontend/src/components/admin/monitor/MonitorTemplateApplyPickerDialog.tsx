import { LiquidButton, LiquidCheckboxField } from '@/components/liquid'
import { computed, onUnmounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { adminAPI } from '@/api/admin'
import type { AssociatedMonitorBrief } from '@/api/admin/channelMonitorTemplate'
import BaseDialog from '@/components/common/BaseDialog'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorTemplateApplyPickerDialog',
  ['show', 'templateId', 'templateName'],
  ['onClose', 'onApplied'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      templateId: string | null
      templateName: string
    }>()

    const emit = ctx.events<{
      (e: 'close'): void
      (e: 'applied', affected: number): void
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()

    const loading = ref(false)
    const submitting = ref(false)
    const monitors = ref<AssociatedMonitorBrief[]>([])
    const selectedIds = ref<string[]>([])

    const selectedSet = computed(() => new Set(selectedIds.value))
    let requestVersion = 0

    onUnmounted(() => {
      requestVersion++
    })

    watch(
      () => [props.show, props.templateId] as const,
      ([show, id]) => {
        const version = ++requestVersion
        if (!show || id == null) return
        void fetchMonitors(id, version)
      },
      { immediate: true },
    )

    async function fetchMonitors(id: string, version: number) {
      loading.value = true
      monitors.value = []
      selectedIds.value = []
      try {
        const { items } = await adminAPI.channelMonitorTemplate.listAssociatedMonitors(id)
        if (version !== requestVersion) return
        monitors.value = items
        // 默认全选
        selectedIds.value = items.map((m) => m.id)
      } catch (err: unknown) {
        if (version !== requestVersion) return
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        if (version === requestVersion) loading.value = false
      }
    }

    function toggle(id: string) {
      const idx = selectedIds.value.indexOf(id)
      if (idx >= 0) selectedIds.value.splice(idx, 1)
      else selectedIds.value.push(id)
    }

    function selectAll() {
      selectedIds.value = monitors.value.map((m) => m.id)
    }

    function selectNone() {
      selectedIds.value = []
    }

    async function handleApply() {
      if (props.templateId == null || selectedIds.value.length === 0 || submitting.value) return
      submitting.value = true
      try {
        const { affected } = await adminAPI.channelMonitorTemplate.apply(props.templateId, [
          ...selectedIds.value,
        ])
        appStore.showSuccess(t('admin.channelMonitor.template.applySuccess', { n: affected }))
        emit('applied', affected)
        emit('close')
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        submitting.value = false
      }
    }

    const $ = ui.bindings({
      t,
      submitting,
      selectedIds,
      handleApply,
      loading,
      monitors,
      selectAll,
      selectNone,
      toggle,
      selectedSet,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.channelMonitor.template.applyPickerTitle', {
            name: ctx.props.templateName,
          }),
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div className="components-admin-monitor-monitor-template-apply-picker-dialog__panel-3">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      className: '',
                      onClick: () => {
                        ctx.emit('close')
                      },
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      className: '',
                      disabled: $.submitting || $.selectedIds.length === 0,
                      onClick: $.handleApply,
                    })}
                  >
                    {ui.text(
                      $.submitting
                        ? $.t('common.submitting')
                        : $.t('admin.channelMonitor.template.applyPickerConfirm', {
                            n: $.selectedIds.length,
                          }),
                    )}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {
          <p className="components-admin-monitor-monitor-template-apply-picker-dialog__description">
            {ui.text($.t('admin.channelMonitor.template.applyPickerHint'))}
          </p>
        }
        {$.loading ? (
          <div className="components-admin-monitor-monitor-template-apply-picker-dialog__panel">
            {ui.text($.t('common.loading'))}
          </div>
        ) : $.monitors.length === 0 ? (
          <div className="components-admin-monitor-monitor-template-apply-picker-dialog__panel">
            {ui.text($.t('admin.channelMonitor.template.applyPickerEmpty'))}
          </div>
        ) : (
          <div>
            {
              <div className="components-admin-monitor-monitor-template-apply-picker-dialog__panel-2">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      className: 'components-admin-monitor-monitor-template-apply-picker-dialog__action',
                      onClick: $.selectAll,
                    })}
                  >
                    {ui.text($.t('common.selectAll'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      className: 'components-admin-monitor-monitor-template-apply-picker-dialog__action-2',
                      onClick: $.selectNone,
                    })}
                  >
                    {ui.text($.t('admin.channelMonitor.template.selectNone'))}
                  </LiquidButton>
                }
                {
                  <span className="components-admin-monitor-monitor-template-apply-picker-dialog__text">
                    {ui.text(
                      $.t('admin.channelMonitor.template.selectedCount', {
                        n: $.selectedIds.length,
                        total: $.monitors.length,
                      }),
                    )}
                  </span>
                }
              </div>
            }
            {
              <ul className="components-admin-monitor-monitor-template-apply-picker-dialog__list">
                {ui.list($.monitors, (m) => (
                  <li
                    key={m.id}
                    {...ui.dom({
                      className: 'components-admin-monitor-monitor-template-apply-picker-dialog__item',
                      onClick: () => {
                        $.toggle(m.id)
                      },
                    })}
                  >
                    {
                      <LiquidCheckboxField
                        {...ui.props({
                          type: 'checkbox',
                          checked: $.selectedSet.has(m.id),
                          className: 'components-admin-monitor-monitor-template-apply-picker-dialog__field',
                          onClick: ui.event(['stop'], () => {
                            $.toggle(m.id)
                          }),
                        })}
                      />
                    }
                    {
                      <span className="components-admin-monitor-monitor-template-apply-picker-dialog__text-2">
                        {ui.text(m.name)}
                      </span>
                    }
                    {
                      <span className="components-admin-monitor-monitor-template-apply-picker-dialog__text-3">
                        {ui.text(m.provider)}
                      </span>
                    }
                    {m.provider === 'openai' ? (
                      <span className="components-admin-monitor-monitor-template-apply-picker-dialog__text-3">
                        {ui.text(m.api_mode)}
                      </span>
                    ) : null}
                    {!m.enabled ? (
                      <span className="components-admin-monitor-monitor-template-apply-picker-dialog__text-4">
                        {ui.text($.t('admin.channelMonitor.onlyDisabled').replace(/^仅|^Only /, ''))}
                      </span>
                    ) : null}
                  </li>
                ))}
              </ul>
            }
          </div>
        )}
      </BaseDialog>
    )
  },
)
