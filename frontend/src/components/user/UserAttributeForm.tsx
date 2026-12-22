import { LiquidInput, LiquidTextarea, LiquidCheckboxField } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { ref, watch, onMounted } from '@/ui/state'
import { adminAPI } from '@/api/admin'
import type { UserAttributeDefinition, UserAttributeValuesMap } from '@/types'
import Select from '@/components/common/Select'

import * as ui from '@/ui/view'

export default ui.view('UserAttributeForm', ['userId', 'modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  interface Props {
    userId?: string
    modelValue: UserAttributeValuesMap
  }

  interface Emits {
    (e: 'update:modelValue', value: UserAttributeValuesMap): void
  }

  const props = ctx.inputs<Props>()
  const emit = ctx.events<Emits>()

  const loading = ref(false)
  const attributes = ref<UserAttributeDefinition[]>([])
  const localValues = ref<UserAttributeValuesMap>({})
  let requestVersion = 0

  const loadAttributes = async () => {
    loading.value = true
    try {
      attributes.value = await adminAPI.userAttributes.listEnabledDefinitions()
    } catch (error) {
      console.error('Failed to load attributes:', error)
    } finally {
      loading.value = false
    }
  }

  const loadUserValues = async () => {
    if (!props.userId) return
    const version = ++requestVersion

    try {
      const values = await adminAPI.userAttributes.getUserAttributeValues(props.userId)
      if (version !== requestVersion) return
      const valuesMap: UserAttributeValuesMap = {}
      values.forEach((v) => {
        valuesMap[v.attribute_id] = v.value
      })
      localValues.value = { ...valuesMap }
      emit('update:modelValue', localValues.value)
    } catch (error) {
      console.error('Failed to load user attribute values:', error)
    }
  }

  const emitChange = () => {
    emit('update:modelValue', { ...localValues.value })
  }

  const isOptionSelected = (attrId: string, optionValue: string): boolean => {
    const value = localValues.value[attrId]
    if (!value) return false
    try {
      const arr = JSON.parse(value)
      return Array.isArray(arr) && arr.includes(optionValue)
    } catch {
      return false
    }
  }

  const toggleMultiSelectOption = (attrId: string, optionValue: string) => {
    let arr: string[] = []
    const value = localValues.value[attrId]
    if (value) {
      try {
        arr = JSON.parse(value)
        if (!Array.isArray(arr)) arr = []
      } catch {
        arr = []
      }
    }

    const index = arr.indexOf(optionValue)
    if (index > -1) {
      arr.splice(index, 1)
    } else {
      arr.push(optionValue)
    }

    localValues.value[attrId] = JSON.stringify(arr)
    emitChange()
  }

  watch(
    () => props.modelValue,
    (newVal) => {
      if (newVal && Object.keys(newVal).length > 0) {
        localValues.value = { ...newVal }
      }
    },
    { immediate: true },
  )

  watch(
    () => props.userId,
    (newUserId, _, onCleanup) => {
      onCleanup(() => {
        requestVersion++
      })
      localValues.value = {}
      if (newUserId) {
        loadUserValues()
      }
    },
    { immediate: true },
  )

  onMounted(() => {
    loadAttributes()
  })

  const $ = ui.bindings({
    attributes,
    emitChange,
    localValues,
    isOptionSelected,
    toggleMultiSelectOption,
    loading,
  })
  return () =>
    $.attributes.length > 0 ? (
      <div className="components-user-user-attribute-form__panel">
        {ui.list($.attributes, (attr) => (
          <div key={attr.id}>
            {
              <label className="input-label">
                {ui.text(attr.name)}{' '}
                {attr.required ? (
                  <span className="components-user-user-attribute-form__text">{'*'}</span>
                ) : null}
              </label>
            }
            {attr.type === 'text' || attr.type === 'email' || attr.type === 'url' ? (
              <LiquidInput passwordToggle={false}
                {...ui.dom(
                  {
                    type: attr.type === 'text' ? 'text' : attr.type,
                    required: attr.required,
                    placeholder: attr.placeholder,
                    className: 'input',
                    onInput: $.emitChange,
                  },
                  ui.control(
                    'input',
                    attr.type === 'text' ? 'text' : attr.type,
                    $.localValues[attr.id],
                    ($next: any) => {
                      $.localValues[attr.id] = $next
                    },
                    [],
                    undefined,
                  ),
                )}
              />
            ) : attr.type === 'number' ? (
              <LiquidInput
                {...ui.dom(
                  {
                    type: 'number',
                    required: attr.required,
                    placeholder: attr.placeholder,
                    min: attr.validation?.min,
                    max: attr.validation?.max,
                    className: 'input',
                    onInput: $.emitChange,
                  },
                  ui.control(
                    'input',
                    'number',
                    $.localValues[attr.id],
                    ($next: any) => {
                      $.localValues[attr.id] = $next
                    },
                    ['number'],
                    undefined,
                  ),
                )}
              />
            ) : attr.type === 'date' ? (
              <DateTimePicker
                {...ui.props({
                  type: 'date',
                  required: attr.required,
                  className: 'input',
                  onUpdateModelValue: ui.chain(($next: any) => {
                    $.localValues[attr.id] = $next
                  }, $.emitChange),
                  modelValue: $.localValues[attr.id],
                })}
              />
            ) : attr.type === 'textarea' ? (
              <LiquidTextarea
                {...ui.dom(
                  {
                    required: attr.required,
                    placeholder: attr.placeholder,
                    rows: '3',
                    className: 'input',
                    onInput: $.emitChange,
                  },
                  ui.control(
                    'textarea',
                    '',
                    $.localValues[attr.id],
                    ($next: any) => {
                      $.localValues[attr.id] = $next
                    },
                    [],
                    undefined,
                  ),
                )}
              />
            ) : attr.type === 'select' ? (
              <Select
                {...ui.props({
                  options: attr.options || [],
                  onChange: $.emitChange,
                  modelValue: $.localValues[attr.id],
                  onUpdateModelValue: ($next: any) => {
                    $.localValues[attr.id] = $next
                  },
                })}
              />
            ) : attr.type === 'multi_select' ? (
              <div className="components-user-user-attribute-form__panel-2">
                {ui.list(attr.options, (opt) => (
                  <label key={opt.value} className="components-user-user-attribute-form__label">
                    {
                      <LiquidCheckboxField
                        {...ui.props({
                          type: 'checkbox',
                          value: opt.value,
                          checked: $.isOptionSelected(attr.id, opt.value),
                          onNativeChange: () => {
                            $.toggleMultiSelectOption(attr.id, opt.value)
                          },
                          className: 'components-user-user-attribute-form__field',
                        })}
                      />
                    }
                    {
                      <span className="components-user-user-attribute-form__text-2">
                        {ui.text(opt.label)}
                      </span>
                    }
                  </label>
                ))}
              </div>
            ) : null}
            {attr.description ? <p className="input-hint">{ui.text(attr.description)}</p> : null}
          </div>
        ))}
      </div>
    ) : $.loading ? (
      <div className="components-user-user-attribute-form__panel-3">
        {<LoadingSpinner {...ui.props({ size: 'sm', color: 'inherit', decorative: true })} />}
      </div>
    ) : null
})
