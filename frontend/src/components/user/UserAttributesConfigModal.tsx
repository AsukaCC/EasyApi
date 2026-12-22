import { LiquidButton, LiquidInput, LiquidCheckboxField, LiquidBadge } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { UserAttributeDefinition, UserAttributeType, UserAttributeOption } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import { createStableObjectKeyResolver } from '@/utils/stableObjectKey'

import * as ui from '@/ui/view'

export default ui.view('UserAttributesConfigModal', ['show'], ['onClose'], ['show'], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  interface Props {
    show: boolean
  }

  interface Emits {
    (e: 'close'): void
  }

  const props = ctx.inputs<Props>()
  const emit = ctx.events<Emits>()

  const attributeTypes: UserAttributeType[] = [
    'text',
    'textarea',
    'number',
    'email',
    'url',
    'date',
    'select',
    'multi_select',
  ]

  const loading = ref(false)
  const saving = ref(false)
  const attributes = ref<UserAttributeDefinition[]>([])
  const showEditModal = ref(false)
  const showDeleteDialog = ref(false)
  const editingAttribute = ref<UserAttributeDefinition | null>(null)
  const deletingAttribute = ref<UserAttributeDefinition | null>(null)
  const getOptionKey = createStableObjectKeyResolver<UserAttributeOption>('user-attr-option')

  const form = reactive({
    key: '',
    name: '',
    type: 'text' as UserAttributeType,
    description: '',
    placeholder: '',
    required: false,
    enabled: true,
    options: [] as UserAttributeOption[],
  })

  const loadAttributes = async () => {
    loading.value = true
    try {
      attributes.value = await adminAPI.userAttributes.listDefinitions()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.users.attributes.failedToLoad'))
    } finally {
      loading.value = false
    }
  }

  const openCreateModal = () => {
    editingAttribute.value = null
    form.key = ''
    form.name = ''
    form.type = 'text'
    form.description = ''
    form.placeholder = ''
    form.required = false
    form.enabled = true
    form.options = []
    showEditModal.value = true
  }

  const openEditModal = (attr: UserAttributeDefinition) => {
    editingAttribute.value = attr
    form.key = attr.key
    form.name = attr.name
    form.type = attr.type
    form.description = attr.description || ''
    form.placeholder = attr.placeholder || ''
    form.required = attr.required
    form.enabled = attr.enabled
    form.options = attr.options ? attr.options.map((opt) => ({ ...opt })) : []
    showEditModal.value = true
  }

  const closeEditModal = () => {
    showEditModal.value = false
    editingAttribute.value = null
  }

  const addOption = () => {
    form.options.push({ value: '', label: '' })
  }

  const removeOption = (index: number) => {
    form.options.splice(index, 1)
  }

  const handleSave = async () => {
    if (!form.key.trim()) {
      appStore.showError(t('admin.users.attributes.keyRequired'))
      return
    }
    if (!form.name.trim()) {
      appStore.showError(t('admin.users.attributes.nameRequired'))
      return
    }
    if ((form.type === 'select' || form.type === 'multi_select') && form.options.length === 0) {
      appStore.showError(t('admin.users.attributes.optionsRequired'))
      return
    }
    saving.value = true
    try {
      const data = {
        key: form.key,
        name: form.name,
        type: form.type,
        description: form.description,
        placeholder: form.placeholder,
        required: form.required,
        enabled: form.enabled,
        options: form.type === 'select' || form.type === 'multi_select' ? form.options : undefined,
      }

      if (editingAttribute.value) {
        await adminAPI.userAttributes.updateDefinition(editingAttribute.value.id, data)
        appStore.showSuccess(t('admin.users.attributes.updated'))
      } else {
        await adminAPI.userAttributes.createDefinition(data)
        appStore.showSuccess(t('admin.users.attributes.created'))
      }

      closeEditModal()
      loadAttributes()
    } catch (error: any) {
      const msg = editingAttribute.value
        ? t('admin.users.attributes.failedToUpdate')
        : t('admin.users.attributes.failedToCreate')
      appStore.showError(error.response?.data?.detail || msg)
    } finally {
      saving.value = false
    }
  }

  const confirmDelete = (attr: UserAttributeDefinition) => {
    deletingAttribute.value = attr
    showDeleteDialog.value = true
  }

  const handleDelete = async () => {
    if (!deletingAttribute.value) return

    try {
      await adminAPI.userAttributes.deleteDefinition(deletingAttribute.value.id)
      appStore.showSuccess(t('admin.users.attributes.deleted'))
      showDeleteDialog.value = false
      deletingAttribute.value = null
      loadAttributes()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.users.attributes.failedToDelete'))
    }
  }

  watch(
    () => props.show,
    (isShow) => {
      if (isShow) {
        loadAttributes()
      }
    },
  )

  const $ = ui.bindings({
    t,
    emit,
    openCreateModal,
    loading,
    attributes,
    openEditModal,
    confirmDelete,
    showEditModal,
    editingAttribute,
    closeEditModal,
    saving,
    handleSave,
    form,
    attributeTypes,
    getOptionKey,
    removeOption,
    addOption,
    showDeleteDialog,
    deletingAttribute,
    handleDelete,
  })
  return () => (
    <>
      {
        <BaseDialog
          {...ui.props({
            show: ctx.props.show,
            title: $.t('admin.users.attributes.title'),
            width: 'wide',
            onClose: () => {
              $.emit('close')
            },
            slots: {
              footer: () => (
                <div className="components-user-user-attributes-config-modal__panel-12">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        onClick: () => {
                          $.emit('close')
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
          {
            <div className="components-user-user-attributes-config-modal__panel">
              {
                <div className="components-user-user-attributes-config-modal__panel-2">
                  {
                    <p className="components-user-user-attributes-config-modal__description">
                      {ui.text($.t('admin.users.attributes.description'))}
                    </p>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        size: 'sm',
                        onClick: $.openCreateModal,
                        className: '',
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            name: 'plus',
                            size: 'sm',
                            className: 'components-user-user-attributes-config-modal__icon',
                            strokeWidth: 2,
                          })}
                        />
                      }{' '}
                      {ui.text($.t('admin.users.attributes.addAttribute'))}
                    </LiquidButton>
                  }
                </div>
              }
              {$.loading ? (
                <LoadingState
                  {...ui.props({
                    variant: 'section',
                    size: 'sm',
                    className: 'components-user-user-attributes-config-modal__panel-3',
                  })}
                />
              ) : $.attributes.length === 0 ? (
                <div className="components-user-user-attributes-config-modal__panel-4">
                  {
                    <svg
                      {...ui.dom({
                        className: 'components-user-user-attributes-config-modal__icon-3',
                        fill: 'none',
                        stroke: 'currentColor',
                        viewBox: '0 0 24 24',
                        strokeWidth: '1',
                      })}
                    >
                      {
                        <path
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          d="M9.568 3H5.25A2.25 2.25 0 003 5.25v4.318c0 .597.237 1.17.659 1.591l9.581 9.581c.699.699 1.78.872 2.607.33a18.095 18.095 0 005.223-5.223c.542-.827.369-1.908-.33-2.607L11.16 3.66A2.25 2.25 0 009.568 3z"
                        />
                      }
                      {<path strokeLinecap="round" strokeLinejoin="round" d="M6 6h.008v.008H6V6z" />}
                    </svg>
                  }
                  {
                    <p className="components-user-user-attributes-config-modal__description-2">
                      {ui.text($.t('admin.users.attributes.noAttributes'))}
                    </p>
                  }
                  {
                    <p className="components-user-user-attributes-config-modal__description-3">
                      {ui.text($.t('admin.users.attributes.noAttributesHint'))}
                    </p>
                  }
                </div>
              ) : (
                <div className="components-user-user-attributes-config-modal__panel-5">
                  {ui.list($.attributes, (attr) => (
                    <div key={attr.id} className="components-user-user-attributes-config-modal__panel-6">
                      {
                        <div
                          {...ui.dom({
                            className: 'components-user-user-attributes-config-modal__panel-7',
                            title: $.t('admin.users.attributes.dragToReorder'),
                          })}
                        >
                          {<Icon {...ui.props({ name: 'menu', size: 'md' })} />}
                        </div>
                      }
                      {
                        <div className="components-user-user-attributes-config-modal__panel-8">
                          {
                            <div className="components-user-user-attributes-config-modal__panel-9">
                              {
                                <span className="components-user-user-attributes-config-modal__text">
                                  {ui.text(attr.name)}
                                </span>
                              }
                              {
                                <span className="components-user-user-attributes-config-modal__text-2">
                                  {ui.text(attr.key)}
                                </span>
                              }
                              {attr.required ? (
                                <LiquidBadge size="sm" variant="destructive" className="components-user-user-attributes-config-modal__text-3">
                                  {ui.text($.t('admin.users.attributes.required'))}
                                </LiquidBadge>
                              ) : null}
                              {!attr.enabled ? (
                                <LiquidBadge size="sm" variant="secondary" className="components-user-user-attributes-config-modal__text-3">
                                  {ui.text($.t('common.disabled'))}
                                </LiquidBadge>
                              ) : null}
                            </div>
                          }
                          {
                            <div className="components-user-user-attributes-config-modal__panel-10">
                              {
                                <LiquidBadge size="sm" variant="secondary">
                                  {ui.text($.t(`admin.users.attributes.types.${attr.type}`))}
                                </LiquidBadge>
                              }
                              {attr.description ? (
                                <span className="components-user-user-attributes-config-modal__text-4">
                                  {ui.text(attr.description)}
                                </span>
                              ) : null}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="components-user-user-attributes-config-modal__panel-11">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.openEditModal(attr)
                                },
                                className: 'components-user-user-attributes-config-modal__action',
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
                                  $.confirmDelete(attr)
                                },
                                className: 'components-user-user-attributes-config-modal__action-2',
                                title: $.t('common.delete'),
                              })}
                            >
                              {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ))}
                </div>
              )}
            </div>
          }
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.showEditModal,
            title: $.editingAttribute
              ? $.t('admin.users.attributes.editAttribute')
              : $.t('admin.users.attributes.addAttribute'),
            width: 'normal',
            onClose: $.closeEditModal,
            slots: {
              footer: () => (
                <div className="components-user-user-attributes-config-modal__panel-15">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        onClick: $.closeEditModal,
                        type: 'button',
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'aria-busy': $.saving,
                        type: 'submit',
                        form: 'attribute-form',
                        disabled: $.saving,
                        className: '',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({ loading: $.saving, loadingText: $.t('common.saving') })}
                        >
                          {ui.text($.editingAttribute ? $.t('common.update') : $.t('common.create'))}
                        </LoadingButtonContent>
                      }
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
                id: 'attribute-form',
                onSubmit: ui.event(['prevent'], $.handleSave),
                className: 'components-user-user-attributes-config-modal__panel',
              })}
            >
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.attributes.key'))}</label>}
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'text',
                          required: true,
                          pattern: '^[a-zA-Z][a-zA-Z0-9_]*$',
                          className: 'components-user-user-attributes-config-modal__field input',
                          placeholder: $.t('admin.users.attributes.keyHint'),
                          disabled: !!$.editingAttribute,
                        },
                        ui.control(
                          'input',
                          'text',
                          $.form.key,
                          ($next: any) => {
                            $.form.key = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {<p className="input-hint">{ui.text($.t('admin.users.attributes.keyHint'))}</p>}
                </div>
              }
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.attributes.name'))}</label>}
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'text',
                          required: true,
                          className: 'input',
                          placeholder: $.t('admin.users.attributes.nameHint'),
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
                  {<label className="input-label">{ui.text($.t('admin.users.attributes.type'))}</label>}
                  {
                    <Select
                      {...ui.props({
                        options: $.attributeTypes.map((type) => ({
                          value: type,
                          label: $.t(`admin.users.attributes.types.${type}`),
                        })),
                        modelValue: $.form.type,
                        onUpdateModelValue: ($next: any) => {
                          $.form.type = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {$.form.type === 'select' || $.form.type === 'multi_select' ? (
                <div className="components-user-user-attributes-config-modal__panel-13">
                  {<label className="input-label">{ui.text($.t('admin.users.attributes.options'))}</label>}
                  {ui.list($.form.options, (option, index) => (
                    <div
                      key={$.getOptionKey(option)}
                      className="components-user-user-attributes-config-modal__panel-9"
                    >
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              type: 'text',
                              className: 'components-user-user-attributes-config-modal__field-2 input',
                              placeholder: $.t('admin.users.attributes.optionValue'),
                              required: true,
                            },
                            ui.control(
                              'input',
                              'text',
                              option.value,
                              ($next: any) => {
                                option.value = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              type: 'text',
                              className: 'components-user-user-attributes-config-modal__field-3 input',
                              placeholder: $.t('admin.users.attributes.optionLabel'),
                              required: true,
                            },
                            ui.control(
                              'input',
                              'text',
                              option.label,
                              ($next: any) => {
                                option.label = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.removeOption(index)
                            },
                            className: 'components-user-user-attributes-config-modal__action-3',
                          })}
                        >
                          {<Icon {...ui.props({ name: 'x', size: 'sm', strokeWidth: 2 })} />}
                        </LiquidButton>
                      }
                    </div>
                  ))}
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        size: 'sm',
                        type: 'button',
                        onClick: $.addOption,
                        className: '',
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            name: 'plus',
                            size: 'sm',
                            className: 'components-user-user-attributes-config-modal__icon-4',
                            strokeWidth: 2,
                          })}
                        />
                      }{' '}
                      {ui.text($.t('admin.users.attributes.addOption'))}
                    </LiquidButton>
                  }
                </div>
              ) : null}
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.users.attributes.fieldDescription'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'text',
                          className: 'input',
                          placeholder: $.t('admin.users.attributes.fieldDescriptionHint'),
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
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.users.attributes.placeholder'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'text',
                          className: 'input',
                          placeholder: $.t('admin.users.attributes.placeholderHint'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.form.placeholder,
                          ($next: any) => {
                            $.form.placeholder = $next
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
                <div className="components-user-user-attributes-config-modal__panel-14">
                  {
                    <label className="components-user-user-attributes-config-modal__panel-9">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            {
                              type: 'checkbox',
                              className: 'components-user-user-attributes-config-modal__field-4',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.form.required,
                              ($next: any) => {
                                $.form.required = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <span className="components-user-user-attributes-config-modal__text-5">
                          {ui.text($.t('admin.users.attributes.required'))}
                        </span>
                      }
                    </label>
                  }
                  {
                    <label className="components-user-user-attributes-config-modal__panel-9">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            {
                              type: 'checkbox',
                              className: 'components-user-user-attributes-config-modal__field-4',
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
                        <span className="components-user-user-attributes-config-modal__text-5">
                          {ui.text($.t('admin.users.attributes.enabled'))}
                        </span>
                      }
                    </label>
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
            title: $.t('admin.users.attributes.deleteAttribute'),
            message: $.t('admin.users.attributes.deleteConfirm', {
              name: $.deletingAttribute?.name,
            }),
            confirmText: $.t('common.delete'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.handleDelete,
            onCancel: () => {
              $.showDeleteDialog = false
            },
          })}
        />
      }
    </>
  )
})
