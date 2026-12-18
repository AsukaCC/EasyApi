import { LiquidButton } from '@/components/liquid'
import { ref, reactive, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { ErrorPassthroughRule } from '@/api/admin/errorPassthrough'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import { accountPlatformOptions } from '@/utils/accountPlatforms'

import * as ui from '@/ui/view'

export default ui.view('ErrorPassthroughRulesModal', ['show'], ['onClose'], ['show'], (ctx) => {
  const props = ctx.inputs<{
    show: boolean
  }>()

  const emit = ctx.events<{
    close: []
  }>()

  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  void emit // suppress unused warning - emit is used via $emit in template

  const { t } = useI18n()
  const appStore = useAppStore()

  const rules = ref<ErrorPassthroughRule[]>([])
  const loading = ref(false)
  const submitting = ref(false)
  const showCreateModal = ref(false)
  const showEditModal = ref(false)
  const showDeleteDialog = ref(false)
  const editingRule = ref<ErrorPassthroughRule | null>(null)
  const deletingRule = ref<ErrorPassthroughRule | null>(null)

  // Form inputs for arrays
  const errorCodesInput = ref('')
  const keywordsInput = ref('')

  const form = reactive({
    name: '',
    enabled: true,
    priority: 0,
    match_mode: 'any' as 'any' | 'all',
    platforms: [] as string[],
    passthrough_code: true,
    response_code: null as number | null,
    passthrough_body: true,
    custom_message: null as string | null,
    skip_monitoring: false,
    description: null as string | null,
  })

  const matchModeOptions = computed(() => [
    {
      value: 'any',
      label: t('admin.errorPassthrough.matchMode.any'),
      description: t('admin.errorPassthrough.matchMode.anyHint'),
    },
    {
      value: 'all',
      label: t('admin.errorPassthrough.matchMode.all'),
      description: t('admin.errorPassthrough.matchMode.allHint'),
    },
  ])

  const platformOptions = computed(() => accountPlatformOptions(t))

  // Load rules when dialog opens
  watch(
    () => props.show,
    (newVal) => {
      if (newVal) {
        loadRules()
      }
    },
  )

  const loadRules = async () => {
    loading.value = true
    try {
      rules.value = await adminAPI.errorPassthrough.list()
    } catch (error) {
      appStore.showError(t('admin.errorPassthrough.failedToLoad'))
      console.error('Error loading rules:', error)
    } finally {
      loading.value = false
    }
  }

  const resetForm = () => {
    form.name = ''
    form.enabled = true
    form.priority = 0
    form.match_mode = 'any'
    form.platforms = []
    form.passthrough_code = true
    form.response_code = null
    form.passthrough_body = true
    form.custom_message = null
    form.skip_monitoring = false
    form.description = null
    errorCodesInput.value = ''
    keywordsInput.value = ''
  }

  const closeFormModal = () => {
    showCreateModal.value = false
    showEditModal.value = false
    editingRule.value = null
    resetForm()
  }

  const handleEdit = (rule: ErrorPassthroughRule) => {
    editingRule.value = rule
    form.name = rule.name
    form.enabled = rule.enabled
    form.priority = rule.priority
    form.match_mode = rule.match_mode
    form.platforms = [...rule.platforms]
    form.passthrough_code = rule.passthrough_code
    form.response_code = rule.response_code
    form.passthrough_body = rule.passthrough_body
    form.custom_message = rule.custom_message
    form.skip_monitoring = rule.skip_monitoring
    form.description = rule.description
    errorCodesInput.value = rule.error_codes.join(', ')
    keywordsInput.value = rule.keywords.join('\n')
    showEditModal.value = true
  }

  const handleDelete = (rule: ErrorPassthroughRule) => {
    deletingRule.value = rule
    showDeleteDialog.value = true
  }

  const parseErrorCodes = (): number[] => {
    if (!errorCodesInput.value.trim()) return []
    return errorCodesInput.value
      .split(/[,\s]+/)
      .map((s) => parseInt(s.trim(), 10))
      .filter((n) => !isNaN(n) && n > 0)
  }

  const parseKeywords = (): string[] => {
    if (!keywordsInput.value.trim()) return []
    return keywordsInput.value
      .split('\n')
      .map((s) => s.trim())
      .filter((s) => s.length > 0)
  }

  const handleSubmit = async () => {
    if (!form.name.trim()) {
      appStore.showError(t('admin.errorPassthrough.nameRequired'))
      return
    }

    const errorCodes = parseErrorCodes()
    const keywords = parseKeywords()

    if (errorCodes.length === 0 && keywords.length === 0) {
      appStore.showError(t('admin.errorPassthrough.conditionsRequired'))
      return
    }

    submitting.value = true
    try {
      const data = {
        name: form.name.trim(),
        enabled: form.enabled,
        priority: form.priority,
        error_codes: errorCodes,
        keywords: keywords,
        match_mode: form.match_mode,
        platforms: form.platforms,
        passthrough_code: form.passthrough_code,
        response_code: form.passthrough_code ? null : form.response_code,
        passthrough_body: form.passthrough_body,
        custom_message: form.passthrough_body ? null : form.custom_message,
        skip_monitoring: form.skip_monitoring,
        description: form.description?.trim() || null,
      }

      if (showEditModal.value && editingRule.value) {
        await adminAPI.errorPassthrough.update(editingRule.value.id, data)
        appStore.showSuccess(t('admin.errorPassthrough.ruleUpdated'))
      } else {
        await adminAPI.errorPassthrough.create(data)
        appStore.showSuccess(t('admin.errorPassthrough.ruleCreated'))
      }

      closeFormModal()
      loadRules()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.errorPassthrough.failedToSave'))
      console.error('Error saving rule:', error)
    } finally {
      submitting.value = false
    }
  }

  const toggleEnabled = async (rule: ErrorPassthroughRule) => {
    try {
      const updated = await adminAPI.errorPassthrough.toggleEnabled(rule.id, !rule.enabled)
      rule.enabled = updated.enabled
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.errorPassthrough.failedToToggle'))
      console.error('Error toggling rule:', error)
    }
  }

  const confirmDelete = async () => {
    if (!deletingRule.value) return

    try {
      await adminAPI.errorPassthrough.delete(deletingRule.value.id)
      appStore.showSuccess(t('admin.errorPassthrough.ruleDeleted'))
      showDeleteDialog.value = false
      deletingRule.value = null
      loadRules()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.errorPassthrough.failedToDelete'))
      console.error('Error deleting rule:', error)
    }
  }

  const $ = ui.bindings({
    t,
    showCreateModal,
    loading,
    rules,
    toggleEnabled,
    handleEdit,
    handleDelete,
    showEditModal,
    closeFormModal,
    handleSubmit,
    submitting,
    form,
    errorCodesInput,
    keywordsInput,
    matchModeOptions,
    platformOptions,
    showDeleteDialog,
    deletingRule,
    confirmDelete,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.errorPassthrough.title'),
        width: 'extra-wide',
        onClose: () => {
          ctx.emit('close')
        },
        slots: {
          footer: () => (
            <div className="components-admin-error-passthrough-rules-modal__panel-15">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    onClick: () => {
                      ctx.emit('close')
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
      {
        <div className="components-admin-error-passthrough-rules-modal__panel">
          {
            <div className="components-admin-error-passthrough-rules-modal__panel-2">
              {
                <p className="components-admin-error-passthrough-rules-modal__description">
                  {ui.text($.t('admin.errorPassthrough.description'))}
                </p>
              }
              {
                <LiquidButton
                  {...ui.props({
                    size: 'sm',
                    onClick: () => {
                      $.showCreateModal = true
                    },
                    className: 'btn btn-primary btn-sm',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'plus',
                        size: 'sm',
                        className: 'components-admin-error-passthrough-rules-modal__icon',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.errorPassthrough.createRule'))}
                </LiquidButton>
              }
            </div>
          }
          {$.loading ? (
            <div className="components-admin-error-passthrough-rules-modal__panel-3">
              {
                <Icon
                  {...ui.props({
                    name: 'refresh',
                    size: 'lg',
                    className: 'components-admin-error-passthrough-rules-modal__icon-2',
                  })}
                />
              }
            </div>
          ) : $.rules.length === 0 ? (
            <div className="components-admin-error-passthrough-rules-modal__panel-4">
              {
                <div className="components-admin-error-passthrough-rules-modal__panel-5">
                  {
                    <Icon
                      {...ui.props({
                        name: 'shield',
                        size: 'lg',
                        className: 'components-admin-error-passthrough-rules-modal__icon-3',
                      })}
                    />
                  }
                </div>
              }
              {
                <h4 className="components-admin-error-passthrough-rules-modal__heading">
                  {ui.text($.t('admin.errorPassthrough.noRules'))}
                </h4>
              }
              {
                <p className="components-admin-error-passthrough-rules-modal__description">
                  {ui.text($.t('admin.errorPassthrough.createFirstRule'))}
                </p>
              }
            </div>
          ) : (
            <div className="components-admin-error-passthrough-rules-modal__panel-6">
              {
                <table className="components-admin-error-passthrough-rules-modal__table">
                  {
                    <thead className="components-admin-error-passthrough-rules-modal__header">
                      {
                        <tr>
                          {
                            <th className="components-admin-error-passthrough-rules-modal__heading-2">
                              {ui.text($.t('admin.errorPassthrough.columns.priority'))}
                            </th>
                          }
                          {
                            <th className="components-admin-error-passthrough-rules-modal__heading-2">
                              {ui.text($.t('admin.errorPassthrough.columns.name'))}
                            </th>
                          }
                          {
                            <th className="components-admin-error-passthrough-rules-modal__heading-2">
                              {ui.text($.t('admin.errorPassthrough.columns.conditions'))}
                            </th>
                          }
                          {
                            <th className="components-admin-error-passthrough-rules-modal__heading-2">
                              {ui.text($.t('admin.errorPassthrough.columns.platforms'))}
                            </th>
                          }
                          {
                            <th className="components-admin-error-passthrough-rules-modal__heading-2">
                              {ui.text($.t('admin.errorPassthrough.columns.behavior'))}
                            </th>
                          }
                          {
                            <th className="components-admin-error-passthrough-rules-modal__heading-2">
                              {ui.text($.t('admin.errorPassthrough.columns.status'))}
                            </th>
                          }
                          {
                            <th className="components-admin-error-passthrough-rules-modal__heading-2">
                              {ui.text($.t('admin.errorPassthrough.columns.actions'))}
                            </th>
                          }
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody className="components-admin-error-passthrough-rules-modal__body">
                      {ui.list($.rules, (rule) => (
                        <tr key={rule.id} className="components-admin-error-passthrough-rules-modal__row">
                          {
                            <td className="components-admin-error-passthrough-rules-modal__cell">
                              {
                                <span className="components-admin-error-passthrough-rules-modal__text">
                                  {ui.text(rule.priority)}
                                </span>
                              }
                            </td>
                          }
                          {
                            <td className="components-admin-error-passthrough-rules-modal__cell-2">
                              {
                                <div className="components-admin-error-passthrough-rules-modal__panel-7">
                                  {ui.text(rule.name)}
                                </div>
                              }
                              {rule.description ? (
                                <div className="components-admin-error-passthrough-rules-modal__panel-8">
                                  {ui.text(rule.description)}
                                </div>
                              ) : null}
                            </td>
                          }
                          {
                            <td className="components-admin-error-passthrough-rules-modal__cell-2">
                              {
                                <div className="components-admin-error-passthrough-rules-modal__panel-9">
                                  {ui.list(rule.error_codes.slice(0, 3), (code) => (
                                    <span
                                      key={code}
                                      className="components-admin-error-passthrough-rules-modal__text-2 badge badge-danger"
                                    >
                                      {ui.text(code)}
                                    </span>
                                  ))}
                                  {rule.error_codes.length > 3 ? (
                                    <span className="components-admin-error-passthrough-rules-modal__text-3">
                                      {' +'}
                                      {ui.text(rule.error_codes.length - 3)}
                                    </span>
                                  ) : null}
                                  {ui.list(rule.keywords.slice(0, 1), (keyword) => (
                                    <span
                                      key={keyword}
                                      className="components-admin-error-passthrough-rules-modal__text-2 badge badge-gray"
                                    >
                                      {' "'}
                                      {ui.text(
                                        keyword.length > 10 ? keyword.substring(0, 10) + '...' : keyword,
                                      )}
                                      {'" '}
                                    </span>
                                  ))}
                                  {rule.keywords.length > 1 ? (
                                    <span className="components-admin-error-passthrough-rules-modal__text-3">
                                      {' +'}
                                      {ui.text(rule.keywords.length - 1)}
                                    </span>
                                  ) : null}
                                </div>
                              }
                              {
                                <div className="components-admin-error-passthrough-rules-modal__panel-10">
                                  {ui.text($.t('admin.errorPassthrough.matchMode.' + rule.match_mode))}
                                </div>
                              }
                            </td>
                          }
                          {
                            <td className="components-admin-error-passthrough-rules-modal__cell-2">
                              {rule.platforms.length === 0 ? (
                                <div className="components-admin-error-passthrough-rules-modal__panel-11">
                                  {ui.text($.t('admin.errorPassthrough.allPlatforms'))}
                                </div>
                              ) : (
                                <div className="components-admin-error-passthrough-rules-modal__panel-12">
                                  {ui.list(rule.platforms.slice(0, 2), (platform) => (
                                    <span
                                      key={platform}
                                      className="components-admin-error-passthrough-rules-modal__text-2 badge badge-primary"
                                    >
                                      {ui.text(platform)}
                                    </span>
                                  ))}
                                  {rule.platforms.length > 2 ? (
                                    <span className="components-admin-error-passthrough-rules-modal__text-3">
                                      {' +'}
                                      {ui.text(rule.platforms.length - 2)}
                                    </span>
                                  ) : null}
                                </div>
                              )}
                            </td>
                          }
                          {
                            <td className="components-admin-error-passthrough-rules-modal__cell-2">
                              {
                                <div className="components-admin-error-passthrough-rules-modal__panel-13">
                                  {
                                    <div className="components-admin-error-passthrough-rules-modal__panel-14">
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: rule.passthrough_code ? 'checkCircle' : 'xCircle',
                                            size: 'xs',
                                            className: rule.passthrough_code
                                              ? 'components-admin-error-passthrough-rules-modal__icon-6'
                                              : 'components-admin-error-passthrough-rules-modal__icon-3',
                                          })}
                                        />
                                      }
                                      {
                                        <span className="components-admin-error-passthrough-rules-modal__text-4">
                                          {ui.text($.t('admin.errorPassthrough.code'))}
                                          {': '}
                                          {ui.text(
                                            rule.passthrough_code
                                              ? $.t('admin.errorPassthrough.passthrough')
                                              : rule.response_code || '-',
                                          )}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <div className="components-admin-error-passthrough-rules-modal__panel-14">
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: rule.passthrough_body ? 'checkCircle' : 'xCircle',
                                            size: 'xs',
                                            className: rule.passthrough_body
                                              ? 'components-admin-error-passthrough-rules-modal__icon-6'
                                              : 'components-admin-error-passthrough-rules-modal__icon-3',
                                          })}
                                        />
                                      }
                                      {
                                        <span className="components-admin-error-passthrough-rules-modal__text-4">
                                          {ui.text($.t('admin.errorPassthrough.body'))}
                                          {': '}
                                          {ui.text(
                                            rule.passthrough_body
                                              ? $.t('admin.errorPassthrough.passthrough')
                                              : $.t('admin.errorPassthrough.custom'),
                                          )}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {rule.skip_monitoring ? (
                                    <div className="components-admin-error-passthrough-rules-modal__panel-14">
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: 'checkCircle',
                                            size: 'xs',
                                            className:
                                              'components-admin-error-passthrough-rules-modal__icon-4',
                                          })}
                                        />
                                      }
                                      {
                                        <span className="components-admin-error-passthrough-rules-modal__text-4">
                                          {ui.text($.t('admin.errorPassthrough.skipMonitoring'))}
                                        </span>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              }
                            </td>
                          }
                          {
                            <td className="components-admin-error-passthrough-rules-modal__cell-2">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    onClick: () => {
                                      $.toggleEnabled(rule)
                                    },
                                    className: [
                                      'components-admin-error-passthrough-rules-modal__action-3',
                                      rule.enabled
                                        ? 'components-admin-error-passthrough-rules-modal__action-4'
                                        : 'components-admin-error-passthrough-rules-modal__action-5',
                                    ],
                                  })}
                                >
                                  {
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'components-admin-error-passthrough-rules-modal__text-7',
                                          rule.enabled
                                            ? 'toggle-thumb--on'
                                            : 'components-admin-error-passthrough-rules-modal__text-8',
                                        ],
                                      })}
                                    />
                                  }
                                </LiquidButton>
                              }
                            </td>
                          }
                          {
                            <td className="components-admin-error-passthrough-rules-modal__cell-2">
                              {
                                <div className="components-admin-error-passthrough-rules-modal__panel-14">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.handleEdit(rule)
                                        },
                                        className: 'components-admin-error-passthrough-rules-modal__action',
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
                                          $.handleDelete(rule)
                                        },
                                        className: 'components-admin-error-passthrough-rules-modal__action-2',
                                        title: $.t('common.delete'),
                                      })}
                                    >
                                      {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </td>
                          }
                        </tr>
                      ))}
                    </tbody>
                  }
                </table>
              }
            </div>
          )}
        </div>
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.showCreateModal || $.showEditModal,
            title: $.showEditModal
              ? $.t('admin.errorPassthrough.editRule')
              : $.t('admin.errorPassthrough.createRule'),
            width: 'wide',
            onClose: $.closeFormModal,
            slots: {
              footer: () => (
                <div className="components-admin-error-passthrough-rules-modal__panel-24">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        onClick: $.closeFormModal,
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        onClick: $.handleSubmit,
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                      })}
                    >
                      {$.submitting ? (
                        <Icon
                          {...ui.props({
                            name: 'refresh',
                            size: 'sm',
                            className: 'components-admin-error-passthrough-rules-modal__icon-5',
                          })}
                        />
                      ) : null}{' '}
                      {ui.text($.showEditModal ? $.t('common.update') : $.t('common.create'))}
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
                onSubmit: ui.event(['prevent'], $.handleSubmit),
                className: 'components-admin-error-passthrough-rules-modal__panel',
              })}
            >
              {
                <div className="components-admin-error-passthrough-rules-modal__panel-16">
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.errorPassthrough.form.name'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              type: 'text',
                              required: true,
                              className: 'input',
                              placeholder: $.t('admin.errorPassthrough.form.namePlaceholder'),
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
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.errorPassthrough.form.priority'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            { type: 'number', min: '0', className: 'input' },
                            ui.control(
                              'input',
                              'number',
                              $.form.priority,
                              ($next: any) => {
                                $.form.priority = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p className="input-hint">
                          {ui.text($.t('admin.errorPassthrough.form.priorityHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.errorPassthrough.form.description'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          type: 'text',
                          className: 'input',
                          placeholder: $.t('admin.errorPassthrough.form.descriptionPlaceholder'),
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
                <div className="components-admin-error-passthrough-rules-modal__panel-17">
                  {
                    <h4 className="components-admin-error-passthrough-rules-modal__heading-3">
                      {ui.text($.t('admin.errorPassthrough.form.matchConditions'))}
                    </h4>
                  }
                  {
                    <div className="components-admin-error-passthrough-rules-modal__panel-18">
                      {
                        <div>
                          {
                            <label className="components-admin-error-passthrough-rules-modal__text-2 input-label">
                              {ui.text($.t('admin.errorPassthrough.form.errorCodes'))}
                            </label>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'text',
                                  className: 'components-admin-error-passthrough-rules-modal__field input',
                                  placeholder: $.t('admin.errorPassthrough.form.errorCodesPlaceholder'),
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.errorCodesInput,
                                  ($next: any) => {
                                    $.errorCodesInput = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="components-admin-error-passthrough-rules-modal__text-2 input-hint">
                              {ui.text($.t('admin.errorPassthrough.form.errorCodesHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <label className="components-admin-error-passthrough-rules-modal__text-2 input-label">
                              {ui.text($.t('admin.errorPassthrough.form.keywords'))}
                            </label>
                          }
                          {
                            <textarea
                              {...ui.dom(
                                {
                                  rows: '2',
                                  className: 'components-admin-error-passthrough-rules-modal__field-2 input',
                                  placeholder: $.t('admin.errorPassthrough.form.keywordsPlaceholder'),
                                },
                                ui.control(
                                  'textarea',
                                  '',
                                  $.keywordsInput,
                                  ($next: any) => {
                                    $.keywordsInput = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="components-admin-error-passthrough-rules-modal__text-2 input-hint">
                              {ui.text($.t('admin.errorPassthrough.form.keywordsHint'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-admin-error-passthrough-rules-modal__panel-19">
                      {
                        <label className="components-admin-error-passthrough-rules-modal__text-2 input-label">
                          {ui.text($.t('admin.errorPassthrough.form.matchMode'))}
                        </label>
                      }
                      {
                        <div className="components-admin-error-passthrough-rules-modal__panel-20">
                          {ui.list($.matchModeOptions, (option) => (
                            <label
                              key={option.value}
                              className="components-admin-error-passthrough-rules-modal__label"
                            >
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'radio',
                                      value: option.value,
                                      className: 'components-admin-error-passthrough-rules-modal__field-3',
                                    },
                                    ui.control(
                                      'input',
                                      'radio',
                                      $.form.match_mode,
                                      ($next: any) => {
                                        $.form.match_mode = $next
                                      },
                                      [],
                                      option.value,
                                    ),
                                  )}
                                />
                              }
                              {
                                <div className="components-admin-error-passthrough-rules-modal__panel-21">
                                  {
                                    <span className="components-admin-error-passthrough-rules-modal__text-5">
                                      {ui.text(option.label)}
                                    </span>
                                  }
                                  {
                                    <p className="components-admin-error-passthrough-rules-modal__panel-11">
                                      {ui.text(option.description)}
                                    </p>
                                  }
                                </div>
                              }
                            </label>
                          ))}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-admin-error-passthrough-rules-modal__panel-19">
                      {
                        <label className="components-admin-error-passthrough-rules-modal__text-2 input-label">
                          {ui.text($.t('admin.errorPassthrough.form.platforms'))}
                        </label>
                      }
                      {
                        <div className="components-admin-error-passthrough-rules-modal__panel-22">
                          {ui.list($.platformOptions, (platform) => (
                            <label
                              key={platform.value}
                              className="components-admin-error-passthrough-rules-modal__label-2"
                            >
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'checkbox',
                                      value: platform.value,
                                      className: 'components-admin-error-passthrough-rules-modal__field-4',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.form.platforms,
                                      ($next: any) => {
                                        $.form.platforms = $next
                                      },
                                      [],
                                      platform.value,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-admin-error-passthrough-rules-modal__text-6">
                                  {ui.text(platform.label)}
                                </span>
                              }
                            </label>
                          ))}
                        </div>
                      }
                      {
                        <p className="components-admin-error-passthrough-rules-modal__description-2 input-hint">
                          {ui.text($.t('admin.errorPassthrough.form.platformsHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-admin-error-passthrough-rules-modal__panel-17">
                  {
                    <h4 className="components-admin-error-passthrough-rules-modal__heading-3">
                      {ui.text($.t('admin.errorPassthrough.form.responseBehavior'))}
                    </h4>
                  }
                  {
                    <div className="components-admin-error-passthrough-rules-modal__panel-18">
                      {
                        <div>
                          {
                            <label className="components-admin-error-passthrough-rules-modal__label-3">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'checkbox',
                                      className: 'components-admin-error-passthrough-rules-modal__field-4',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.form.passthrough_code,
                                      ($next: any) => {
                                        $.form.passthrough_code = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-admin-error-passthrough-rules-modal__text-5">
                                  {ui.text($.t('admin.errorPassthrough.form.passthroughCode'))}
                                </span>
                              }
                            </label>
                          }
                          {!$.form.passthrough_code ? (
                            <div className="components-admin-error-passthrough-rules-modal__panel-23">
                              {
                                <label className="components-admin-error-passthrough-rules-modal__text-2 input-label">
                                  {ui.text($.t('admin.errorPassthrough.form.responseCode'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'number',
                                      min: '100',
                                      max: '599',
                                      className:
                                        'components-admin-error-passthrough-rules-modal__field input',
                                      placeholder: '422',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.form.response_code,
                                      ($next: any) => {
                                        $.form.response_code = $next
                                      },
                                      ['number'],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <div>
                          {
                            <label className="components-admin-error-passthrough-rules-modal__label-3">
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'checkbox',
                                      className: 'components-admin-error-passthrough-rules-modal__field-4',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.form.passthrough_body,
                                      ($next: any) => {
                                        $.form.passthrough_body = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span className="components-admin-error-passthrough-rules-modal__text-5">
                                  {ui.text($.t('admin.errorPassthrough.form.passthroughBody'))}
                                </span>
                              }
                            </label>
                          }
                          {!$.form.passthrough_body ? (
                            <div className="components-admin-error-passthrough-rules-modal__panel-23">
                              {
                                <label className="components-admin-error-passthrough-rules-modal__text-2 input-label">
                                  {ui.text($.t('admin.errorPassthrough.form.customMessage'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'text',
                                      className:
                                        'components-admin-error-passthrough-rules-modal__field input',
                                      placeholder: $.t(
                                        'admin.errorPassthrough.form.customMessagePlaceholder',
                                      ),
                                    },
                                    ui.control(
                                      'input',
                                      'text',
                                      $.form.custom_message,
                                      ($next: any) => {
                                        $.form.custom_message = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-admin-error-passthrough-rules-modal__label-3">
                  {
                    <input
                      {...ui.dom(
                        {
                          type: 'checkbox',
                          className: 'components-admin-error-passthrough-rules-modal__field-5',
                        },
                        ui.control(
                          'input',
                          'checkbox',
                          $.form.skip_monitoring,
                          ($next: any) => {
                            $.form.skip_monitoring = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <span className="components-admin-error-passthrough-rules-modal__text-5">
                      {ui.text($.t('admin.errorPassthrough.form.skipMonitoring'))}
                    </span>
                  }
                </div>
              }
              {
                <p className="components-admin-error-passthrough-rules-modal__description-3 input-hint">
                  {ui.text($.t('admin.errorPassthrough.form.skipMonitoringHint'))}
                </p>
              }
              {
                <div className="components-admin-error-passthrough-rules-modal__label-3">
                  {
                    <input
                      {...ui.dom(
                        {
                          type: 'checkbox',
                          className: 'components-admin-error-passthrough-rules-modal__field-4',
                        },
                        ui.control(
                          'input',
                          'checkbox',
                          $.form.enabled,
                          ($next: any) => {
                            $.form.enabled = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <span className="components-admin-error-passthrough-rules-modal__text-5">
                      {ui.text($.t('admin.errorPassthrough.form.enabled'))}
                    </span>
                  }
                </div>
              }
            </form>
          }
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showDeleteDialog,
            title: $.t('admin.errorPassthrough.deleteRule'),
            message: $.t('admin.errorPassthrough.deleteConfirm', {
              name: $.deletingRule?.name,
            }),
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
    </BaseDialog>
  )
})
