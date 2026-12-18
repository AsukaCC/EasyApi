import { LiquidButton } from '@/components/liquid'
import { computed, onBeforeUnmount, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { adminAPI } from '@/api/admin'
import type { APIMode, BodyOverrideMode, Provider } from '@/api/admin/channelMonitor'
import type { ChannelMonitorTemplate } from '@/api/admin/channelMonitorTemplate'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import MonitorAdvancedRequestConfig from '@/components/admin/monitor/MonitorAdvancedRequestConfig'
import MonitorTemplateApplyPickerDialog from '@/components/admin/monitor/MonitorTemplateApplyPickerDialog'
import { useChannelMonitorFormat } from '@/composables/useChannelMonitorFormat'
import {
  PROVIDER_OPENAI,
  PROVIDERS,
  API_MODE_CHAT_COMPLETIONS,
  API_MODE_RESPONSES,
} from '@/constants/channelMonitor'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorTemplateManagerDialog',
  ['show'],
  ['onClose', 'onUpdated'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{ show: boolean }>()
    const emit = ctx.events<{
      (e: 'close'): void
      /** Fired when any template changed (create / update / delete / apply). */
      (e: 'updated'): void
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()
    const { providerPickerClass } = useChannelMonitorFormat()

    const providerTabs = computed<{ value: Provider; label: string }[]>(() => [
      { value: PROVIDER_OPENAI, label: t('monitorCommon.providers.openai') },
    ])

    const activeProvider = ref<Provider>(PROVIDER_OPENAI)
    const templates = ref<ChannelMonitorTemplate[]>([])
    const loading = ref(false)
    let listRequestId = 0
    onBeforeUnmount(() => {
      listRequestId++
    })

    const templatesForActiveProvider = computed(() =>
      templates.value.filter((t) => t.provider === activeProvider.value),
    )

    const countByProvider = computed<Record<Provider, number>>(() => {
      const out = Object.fromEntries(PROVIDERS.map((p) => [p, 0])) as Record<Provider, number>
      for (const t of templates.value) out[t.provider]++
      return out
    })

    // --- form state ---
    interface TemplateForm {
      id: string | null
      name: string
      provider: Provider
      api_mode: APIMode
      description: string
      extra_headers: Record<string, string>
      body_override_mode: BodyOverrideMode
      body_override: Record<string, unknown> | null
    }

    const editing = ref<string | null>(null) // null = list view; 'new' = create; UUID = edit
    const submitting = ref(false)
    const form = reactive<TemplateForm>(emptyForm(PROVIDER_OPENAI))

    function emptyForm(provider: Provider): TemplateForm {
      return {
        id: null,
        name: '',
        provider,
        api_mode: API_MODE_CHAT_COMPLETIONS,
        description: '',
        extra_headers: {},
        body_override_mode: 'off',
        body_override: null,
      }
    }

    function loadForm(tpl: ChannelMonitorTemplate) {
      form.id = tpl.id
      form.name = tpl.name
      form.provider = tpl.provider
      form.api_mode = normalizeAPIMode(tpl.api_mode)
      form.description = tpl.description
      form.extra_headers = { ...(tpl.extra_headers || {}) }
      form.body_override_mode = tpl.body_override_mode
      form.body_override = tpl.body_override ? { ...tpl.body_override } : null
    }

    function openCreateForm() {
      Object.assign(form, emptyForm(activeProvider.value))
      editing.value = 'new'
    }

    function openEditForm(tpl: ChannelMonitorTemplate) {
      loadForm(tpl)
      editing.value = tpl.id
    }

    function backToList() {
      editing.value = null
    }

    // --- data fetch ---
    async function fetchTemplates() {
      const requestId = ++listRequestId
      loading.value = true
      try {
        const { items } = await adminAPI.channelMonitorTemplate.list()
        if (requestId !== listRequestId) return
        templates.value = items
      } catch (err: unknown) {
        if (requestId !== listRequestId) return
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        if (requestId === listRequestId) loading.value = false
      }
    }

    watch(
      () => props.show,
      (show) => {
        if (show) {
          editing.value = null
          fetchTemplates()
        } else {
          listRequestId++
          loading.value = false
        }
      },
      { immediate: true },
    )

    // --- submit ---
    async function handleSubmit() {
      if (submitting.value) return
      if (!form.name.trim()) {
        appStore.showError(t('admin.channelMonitor.template.missingName'))
        return
      }
      submitting.value = true
      try {
        if (editing.value === 'new') {
          await adminAPI.channelMonitorTemplate.create({
            name: form.name.trim(),
            provider: form.provider,
            api_mode: form.provider === PROVIDER_OPENAI ? form.api_mode : API_MODE_CHAT_COMPLETIONS,
            description: form.description.trim(),
            extra_headers: form.extra_headers,
            body_override_mode: form.body_override_mode,
            body_override: form.body_override,
          })
          appStore.showSuccess(t('admin.channelMonitor.template.createSuccess'))
        } else if (editing.value) {
          await adminAPI.channelMonitorTemplate.update(editing.value, {
            name: form.name.trim(),
            api_mode: form.provider === PROVIDER_OPENAI ? form.api_mode : API_MODE_CHAT_COMPLETIONS,
            description: form.description.trim(),
            extra_headers: form.extra_headers,
            body_override_mode: form.body_override_mode,
            body_override: form.body_override,
          })
          appStore.showSuccess(t('admin.channelMonitor.template.updateSuccess'))
        }
        await fetchTemplates()
        emit('updated')
        editing.value = null
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      } finally {
        submitting.value = false
      }
    }

    // --- apply to monitors (picker 流程) ---
    const applyPicker = reactive<{ show: boolean; tpl: ChannelMonitorTemplate | null }>({
      show: false,
      tpl: null,
    })

    function confirmApply(tpl: ChannelMonitorTemplate) {
      applyPicker.tpl = tpl
      applyPicker.show = true
    }

    // picker 提交后触发：刷新模板列表（拿最新 associated_monitors）+ 通知父组件
    async function onApplied(_affected: number) {
      await fetchTemplates()
      emit('updated')
    }

    // --- delete ---
    const confirmDelete = reactive<{ show: boolean; tpl: ChannelMonitorTemplate | null }>({
      show: false,
      tpl: null,
    })

    function handleDelete(tpl: ChannelMonitorTemplate) {
      confirmDelete.tpl = tpl
      confirmDelete.show = true
    }

    const confirmDeleteMessage = computed(() => {
      const tpl = confirmDelete.tpl
      if (!tpl) return ''
      return t('admin.channelMonitor.template.deleteConfirm', {
        name: tpl.name,
        n: tpl.associated_monitors,
      })
    })

    async function doDelete() {
      const tpl = confirmDelete.tpl
      confirmDelete.show = false
      if (!tpl) return
      try {
        await adminAPI.channelMonitorTemplate.del(tpl.id)
        appStore.showSuccess(t('admin.channelMonitor.template.deleteSuccess'))
        await fetchTemplates()
        emit('updated')
      } catch (err: unknown) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      }
    }

    // --- misc ---
    function tabClass(value: Provider): string {
      return activeProvider.value === value
        ? 'components-admin-monitor-monitor-template-manager-dialog__state'
        : 'components-admin-monitor-monitor-template-manager-dialog__state-2'
    }

    function modeBadgeClass(mode: BodyOverrideMode): string {
      switch (mode) {
        case 'merge':
          return 'components-admin-monitor-monitor-template-manager-dialog__state-3'
        case 'replace':
          return 'components-admin-monitor-monitor-template-manager-dialog__state-4'
        default:
          return 'components-admin-monitor-monitor-template-manager-dialog__state-5'
      }
    }

    function modeLabel(mode: BodyOverrideMode): string {
      return t(`admin.channelMonitor.advanced.bodyMode${mode.charAt(0).toUpperCase()}${mode.slice(1)}`)
    }

    const apiModeOptions = computed<{ value: APIMode; label: string; hint: string }[]>(() => [
      {
        value: API_MODE_CHAT_COMPLETIONS,
        label: t('admin.channelMonitor.form.apiModeChatCompletions'),
        hint: t('admin.channelMonitor.form.apiModeChatCompletionsHint'),
      },
      {
        value: API_MODE_RESPONSES,
        label: t('admin.channelMonitor.form.apiModeResponses'),
        hint: t('admin.channelMonitor.form.apiModeResponsesHint'),
      },
    ])

    watch(
      () => form.provider,
      (provider) => {
        if (provider !== PROVIDER_OPENAI) {
          form.api_mode = API_MODE_CHAT_COMPLETIONS
        }
      },
    )

    function normalizeAPIMode(mode: APIMode | undefined | null): APIMode {
      return mode === API_MODE_RESPONSES ? API_MODE_RESPONSES : API_MODE_CHAT_COMPLETIONS
    }

    function apiModeButtonClass(mode: APIMode): string {
      const active = form.api_mode === mode
      if (active) {
        return 'components-admin-monitor-monitor-template-manager-dialog__state-6'
      }
      return 'components-admin-monitor-monitor-template-manager-dialog__state-7'
    }

    function apiModeLabel(mode: APIMode): string {
      return normalizeAPIMode(mode) === API_MODE_RESPONSES
        ? t('admin.channelMonitor.form.apiModeResponses')
        : t('admin.channelMonitor.form.apiModeChatCompletions')
    }

    function apiModeBadgeClass(mode: APIMode): string {
      if (normalizeAPIMode(mode) === API_MODE_RESPONSES) {
        return 'components-admin-monitor-monitor-template-manager-dialog__state-8'
      }
      return 'components-admin-monitor-monitor-template-manager-dialog__state-9'
    }

    const $ = ui.bindings({
      t,
      backToList,
      editing,
      submitting,
      handleSubmit,
      providerTabs,
      activeProvider,
      tabClass,
      countByProvider,
      openCreateForm,
      loading,
      templatesForActiveProvider,
      modeBadgeClass,
      modeLabel,
      apiModeBadgeClass,
      apiModeLabel,
      PROVIDER_OPENAI,
      confirmApply,
      openEditForm,
      handleDelete,
      form,
      providerPickerClass,
      apiModeOptions,
      apiModeButtonClass,
      applyPicker,
      onApplied,
      confirmDelete,
      confirmDeleteMessage,
      doDelete,
    })
    return () => (
      <>
        {
          <BaseDialog
            {...ui.props({
              show: ctx.props.show,
              title: $.t('admin.channelMonitor.template.managerTitle'),
              width: 'wide',
              onClose: () => {
                ctx.emit('close')
              },
              slots: {
                footer: () => (
                  <div className="components-admin-monitor-monitor-template-manager-dialog__panel-15">
                    {
                      <div>
                        {$.editing ? (
                          <LiquidButton
                            {...ui.props({
                              variant: 'outline',
                              className: 'btn btn-secondary',
                              onClick: $.backToList,
                            })}
                          >
                            {ui.text($.t('common.back'))}
                          </LiquidButton>
                        ) : null}
                      </div>
                    }
                    {
                      <div className="components-admin-monitor-monitor-template-manager-dialog__panel-16">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'outline',
                              className: 'btn btn-secondary',
                              onClick: () => {
                                ctx.emit('close')
                              },
                            })}
                          >
                            {ui.text($.t('common.close'))}
                          </LiquidButton>
                        }
                        {$.editing ? (
                          <LiquidButton
                            {...ui.props({
                              className: 'btn btn-primary',
                              disabled: $.submitting,
                              onClick: $.handleSubmit,
                            })}
                          >
                            {ui.text(
                              $.submitting
                                ? $.t('common.submitting')
                                : $.editing === 'new'
                                  ? $.t('common.create')
                                  : $.t('common.update'),
                            )}
                          </LiquidButton>
                        ) : null}
                      </div>
                    }
                  </div>
                ),
              },
            })}
          >
            {
              <div className="components-admin-monitor-monitor-template-manager-dialog__panel">
                {
                  <div
                    role="tablist"
                    className="components-admin-monitor-monitor-template-manager-dialog__panel-2"
                  >
                    {ui.list($.providerTabs, (tab) => (
                      <button
                        key={tab.value}
                        {...ui.dom({
                          type: 'button',
                          role: 'tab',
                          'aria-selected': $.activeProvider === tab.value,
                          className: [
                            'components-admin-monitor-monitor-template-manager-dialog__action',
                            $.tabClass(tab.value),
                          ],
                          onClick: () => {
                            $.activeProvider = tab.value
                          },
                        })}
                      >
                        {ui.text(tab.label)}{' '}
                        {$.countByProvider[tab.value] > 0 ? (
                          <span className="components-admin-monitor-monitor-template-manager-dialog__text">
                            {ui.text($.countByProvider[tab.value])}
                          </span>
                        ) : null}
                      </button>
                    ))}
                  </div>
                }
              </div>
            }
            {!$.editing ? (
              <div className="components-admin-monitor-monitor-template-manager-dialog__panel-3">
                {
                  <div className="components-admin-monitor-monitor-template-manager-dialog__panel-4">
                    {
                      <LiquidButton
                        {...ui.props({
                          size: 'sm',
                          className: 'btn btn-primary btn-sm',
                          onClick: $.openCreateForm,
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'plus',
                              size: 'sm',
                              className: 'components-admin-monitor-monitor-template-manager-dialog__icon',
                            })}
                          />
                        }{' '}
                        {ui.text($.t('admin.channelMonitor.template.createButton'))}
                      </LiquidButton>
                    }
                  </div>
                }
                {$.loading ? (
                  <div className="components-admin-monitor-monitor-template-manager-dialog__panel-5">
                    {ui.text($.t('common.loading'))}
                  </div>
                ) : $.templatesForActiveProvider.length === 0 ? (
                  <div className="components-admin-monitor-monitor-template-manager-dialog__panel-5">
                    {ui.text($.t('admin.channelMonitor.template.emptyState'))}
                  </div>
                ) : (
                  ui.list($.templatesForActiveProvider, (tpl) => (
                    <div
                      key={tpl.id}
                      className="components-admin-monitor-monitor-template-manager-dialog__panel-6"
                    >
                      {
                        <div className="components-admin-monitor-monitor-template-manager-dialog__panel-7">
                          {
                            <div className="components-admin-monitor-monitor-template-manager-dialog__panel-8">
                              {
                                <div className="components-admin-monitor-monitor-template-manager-dialog__panel-9">
                                  {
                                    <span className="components-admin-monitor-monitor-template-manager-dialog__text-2">
                                      {ui.text(tpl.name)}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'components-admin-monitor-monitor-template-manager-dialog__text-3',
                                          $.modeBadgeClass(tpl.body_override_mode),
                                        ],
                                      })}
                                    >
                                      {ui.text($.modeLabel(tpl.body_override_mode))}
                                    </span>
                                  }
                                  {tpl.provider === $.PROVIDER_OPENAI ? (
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'components-admin-monitor-monitor-template-manager-dialog__text-3',
                                          $.apiModeBadgeClass(tpl.api_mode),
                                        ],
                                      })}
                                    >
                                      {ui.text($.apiModeLabel(tpl.api_mode))}
                                    </span>
                                  ) : null}
                                  {tpl.associated_monitors > 0 ? (
                                    <span className="components-admin-monitor-monitor-template-manager-dialog__text-4">
                                      {ui.text(
                                        $.t('admin.channelMonitor.template.associatedCount', {
                                          n: tpl.associated_monitors,
                                        }),
                                      )}
                                    </span>
                                  ) : null}
                                </div>
                              }
                              {tpl.description ? (
                                <p className="components-admin-monitor-monitor-template-manager-dialog__description">
                                  {ui.text(tpl.description)}
                                </p>
                              ) : null}
                              {
                                <p className="components-admin-monitor-monitor-template-manager-dialog__description-2">
                                  {ui.text(
                                    $.t('admin.channelMonitor.template.headersSummary', {
                                      n: Object.keys(tpl.extra_headers || {}).length,
                                    }),
                                  )}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div className="components-admin-monitor-monitor-template-manager-dialog__panel-10">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'outline',
                                    size: 'sm',
                                    className: 'btn btn-secondary btn-sm',
                                    disabled: tpl.associated_monitors === 0,
                                    title: $.t('admin.channelMonitor.template.applyTooltip'),
                                    onClick: () => {
                                      $.confirmApply(tpl)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'refresh',
                                        size: 'sm',
                                        className:
                                          'components-admin-monitor-monitor-template-manager-dialog__icon',
                                      })}
                                    />
                                  }{' '}
                                  {ui.text($.t('admin.channelMonitor.template.applyButton'))}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'outline',
                                    size: 'sm',
                                    className: 'btn btn-secondary btn-sm',
                                    onClick: () => {
                                      $.openEditForm(tpl)
                                    },
                                  })}
                                >
                                  {ui.text($.t('common.edit'))}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'outline',
                                    size: 'sm',
                                    className:
                                      'components-admin-monitor-monitor-template-manager-dialog__action-2 btn btn-secondary btn-sm',
                                    onClick: () => {
                                      $.handleDelete(tpl)
                                    },
                                  })}
                                >
                                  {ui.text($.t('common.delete'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ))
                )}
              </div>
            ) : (
              <div className="components-admin-monitor-monitor-template-manager-dialog__panel-11">
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.channelMonitor.template.form.name'))}{' '}
                        {
                          <span className="components-admin-monitor-monitor-template-manager-dialog__text-5">
                            {'*'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'text',
                            required: true,
                            className: 'input',
                            placeholder: $.t('admin.channelMonitor.template.form.namePlaceholder'),
                          },
                          ui.control(
                            'input',
                            'text',
                            $.form.name,
                            ($next: any) => {
                              $.form.name = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </div>
                }
                {$.editing === 'new' ? (
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.channelMonitor.form.provider'))}{' '}
                        {
                          <span className="components-admin-monitor-monitor-template-manager-dialog__text-5">
                            {'*'}
                          </span>
                        }
                      </label>
                    }
                    {
                      <div className="components-admin-monitor-monitor-template-manager-dialog__panel-12">
                        {ui.list($.providerTabs, (opt) => (
                          <LiquidButton
                            key={opt.value}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              className: [
                                'components-admin-monitor-monitor-template-manager-dialog__action-3',
                                $.providerPickerClass(opt.value, $.form.provider === opt.value),
                              ],
                              onClick: () => {
                                $.form.provider = opt.value
                              },
                            })}
                          >
                            {ui.text(opt.label)}
                          </LiquidButton>
                        ))}
                      </div>
                    }
                  </div>
                ) : null}
                {$.form.provider === $.PROVIDER_OPENAI ? (
                  <div className="components-admin-monitor-monitor-template-manager-dialog__panel-13">
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.channelMonitor.form.apiMode'))}
                      </label>
                    }
                    {
                      <div className="components-admin-monitor-monitor-template-manager-dialog__panel-14">
                        {ui.list($.apiModeOptions, (opt) => (
                          <LiquidButton
                            key={opt.value}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              className: [
                                'components-admin-monitor-monitor-template-manager-dialog__action-4',
                                $.apiModeButtonClass(opt.value),
                              ],
                              onClick: () => {
                                $.form.api_mode = opt.value
                              },
                            })}
                          >
                            {
                              <span className="components-admin-monitor-monitor-template-manager-dialog__text-6">
                                {ui.text(opt.label)}
                              </span>
                            }
                            {
                              <span className="components-admin-monitor-monitor-template-manager-dialog__text-7">
                                {ui.text(opt.hint)}
                              </span>
                            }
                          </LiquidButton>
                        ))}
                      </div>
                    }
                  </div>
                ) : null}
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.channelMonitor.template.form.description'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'text',
                            className: 'input',
                            placeholder: $.t('admin.channelMonitor.template.form.descriptionPlaceholder'),
                          },
                          ui.control(
                            'input',
                            'text',
                            $.form.description,
                            ($next: any) => {
                              $.form.description = $next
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
                  <MonitorAdvancedRequestConfig
                    {...ui.props({
                      provider: $.form.provider,
                      apiMode: $.form.api_mode,
                      extraHeaders: $.form.extra_headers,
                      bodyOverrideMode: $.form.body_override_mode,
                      bodyOverride: $.form.body_override,
                      onUpdateExtraHeaders: ($event: any) => {
                        $.form.extra_headers = $event
                      },
                      onUpdateBodyOverrideMode: ($event: any) => {
                        $.form.body_override_mode = $event
                      },
                      onUpdateBodyOverride: ($event: any) => {
                        $.form.body_override = $event
                      },
                    })}
                  />
                }
              </div>
            )}
          </BaseDialog>
        }
        {
          <MonitorTemplateApplyPickerDialog
            {...ui.props({
              show: $.applyPicker.show,
              templateId: $.applyPicker.tpl ? $.applyPicker.tpl.id : null,
              templateName: $.applyPicker.tpl ? $.applyPicker.tpl.name : '',
              onClose: () => {
                $.applyPicker.show = false
              },
              onApplied: $.onApplied,
            })}
          />
        }
        {
          <ConfirmDialog
            {...ui.props({
              show: $.confirmDelete.show,
              title: $.t('common.delete'),
              message: $.confirmDeleteMessage,
              confirmText: $.t('common.delete'),
              cancelText: $.t('common.cancel'),
              danger: true,
              onConfirm: $.doDelete,
              onCancel: () => {
                $.confirmDelete.show = false
              },
            })}
          />
        }
      </>
    )
  },
)
