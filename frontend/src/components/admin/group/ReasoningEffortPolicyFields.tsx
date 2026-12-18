import { LiquidButton } from '@/components/liquid'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { GroupPlatform } from '@/types'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import {
  createReasoningEffortMappingRow,
  MAX_REASONING_EFFORT_MAPPINGS,
  MAX_REASONING_EFFORT_MODEL_LENGTH,
  normalizeReasoningEffortMatchType,
  reasoningEffortOptionsForPlatform,
  reasoningEffortSourceOptionsForPlatform,
  reasoningEffortOverLimitDeny,
  reasoningEffortOverLimitDowngrade,
  validateReasoningEffortMappings,
  type ReasoningEffortMappingErrorCode,
  type ReasoningEffortMappingRow,
} from '@/views/admin/groupsReasoningEffort'
import './ReasoningEffortPolicyFields.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ReasoningEffortPolicyFields',
  ['idPrefix', 'platform', 'maxEffort', 'overLimit', 'mappings'],
  ['onUpdateMaxEffort', 'onUpdateOverLimit', 'onUpdateMappings'],
  [],
  (ctx) => {
    const props = ctx.inputs<{
      idPrefix: string
      platform: GroupPlatform
      maxEffort: string
      overLimit: string
      mappings: ReasoningEffortMappingRow[]
    }>()

    const emit = ctx.events<{
      (event: 'update:maxEffort', value: string): void
      (event: 'update:overLimit', value: string): void
      (event: 'update:mappings', value: ReasoningEffortMappingRow[]): void
    }>()

    const { t } = useI18n()
    const showValidation = ref(false)
    const maxMappings = MAX_REASONING_EFFORT_MAPPINGS
    const maxModelLength = MAX_REASONING_EFFORT_MODEL_LENGTH
    const reasoningEffortOptions = computed(() => reasoningEffortOptionsForPlatform(props.platform))
    const reasoningEffortSourceOptions = computed(() =>
      reasoningEffortSourceOptionsForPlatform(props.platform),
    )
    const matchTypeOptions = computed(() => [
      { value: 'exact', label: t('admin.groups.form.reasoningEffortMatchExact') },
      { value: 'prefix', label: t('admin.groups.form.reasoningEffortMatchPrefix') },
      { value: 'suffix', label: t('admin.groups.form.reasoningEffortMatchSuffix') },
    ])
    const overLimitOptions = computed(() => [
      {
        value: reasoningEffortOverLimitDowngrade,
        label: t('admin.groups.form.maxReasoningEffortOverLimitDowngrade'),
      },
      {
        value: reasoningEffortOverLimitDeny,
        label: t('admin.groups.form.maxReasoningEffortOverLimitDeny'),
      },
    ])
    const validationErrors = computed(() => validateReasoningEffortMappings(props.mappings, props.platform))
    const mappingCount = computed(() => props.mappings.length)

    const asString = (value: string | number | boolean | null): string => (value == null ? '' : String(value))

    const updateMaxEffort = (value: string | number | boolean | null) => {
      emit('update:maxEffort', asString(value))
    }

    const updateOverLimit = (value: string | number | boolean | null) => {
      emit('update:overLimit', asString(value) || reasoningEffortOverLimitDowngrade)
    }

    const updateMapping = (
      id: string,
      field: 'from' | 'to' | 'match_type',
      value: string | number | boolean | null,
    ) => {
      const nextValue =
        field === 'match_type'
          ? normalizeReasoningEffortMatchType(asString(value)) || undefined
          : asString(value)
      emit(
        'update:mappings',
        props.mappings.map((row) => (row.id === id ? { ...row, [field]: nextValue } : row)),
      )
    }

    const onModelInput = (id: string, event: Event) => {
      const target = event.target as HTMLInputElement | null
      const value = (target?.value ?? '').slice(0, maxModelLength)
      emit(
        'update:mappings',
        props.mappings.map((row) => (row.id === id ? { ...row, model: value } : row)),
      )
    }

    const addMapping = () => {
      if (mappingCount.value >= maxMappings) return
      emit('update:mappings', [...props.mappings, createReasoningEffortMappingRow()])
    }

    const removeMapping = (id: string) => {
      emit(
        'update:mappings',
        props.mappings.filter((row) => row.id !== id),
      )
    }

    const mappingErrorText = (code: ReasoningEffortMappingErrorCode | undefined): string =>
      code ? t(`admin.groups.form.${code}`) : ''

    const validate = (): boolean => {
      showValidation.value = true
      return Object.keys(validationErrors.value).length === 0
    }

    const resetValidation = () => {
      showValidation.value = false
    }

    const exposedHandle = ctx.expose({ validate, resetValidation })

    const $ = ui.bindings({
      t,
      reasoningEffortOptions,
      updateMaxEffort,
      overLimitOptions,
      updateOverLimit,
      mappingCount,
      maxMappings,
      addMapping,
      showValidation,
      validationErrors,
      matchTypeOptions,
      updateMapping,
      mappingErrorText,
      maxModelLength,
      onModelInput,
      reasoningEffortSourceOptions,
      removeMapping,
    })
    return Object.assign(
      () => (
        <section
          {...ui.dom({
            'data-s-14dde5d78': '',
            className: 'reasoning-policy',
            'aria-label': $.t('admin.groups.form.reasoningEffortMappings'),
          })}
        >
          {
            <div data-s-14dde5d78="" className="reasoning-policy__field">
              {
                <label
                  {...ui.dom({
                    'data-s-14dde5d78': '',
                    htmlFor: `${ctx.props.idPrefix}-max-effort`,
                    className: 'input-label',
                  })}
                >
                  {ui.text($.t('admin.groups.form.maxReasoningEffort'))}
                </label>
              }
              {
                <Select
                  {...ui.props({
                    'data-s-14dde5d78': '',
                    id: `${ctx.props.idPrefix}-max-effort`,
                    modelValue: ctx.props.maxEffort,
                    options: $.reasoningEffortOptions,
                    placeholder: $.t('admin.groups.form.maxReasoningEffortUnlimited'),
                    'aria-label': $.t('admin.groups.form.maxReasoningEffort'),
                    searchable: false,
                    clearable: true,
                    onUpdateModelValue: $.updateMaxEffort,
                  })}
                />
              }
              {
                <p data-s-14dde5d78="" className="input-hint">
                  {ui.text($.t('admin.groups.form.maxReasoningEffortHint'))}
                </p>
              }
            </div>
          }
          {
            <div data-s-14dde5d78="" className="reasoning-policy__field">
              {
                <label
                  {...ui.dom({
                    'data-s-14dde5d78': '',
                    htmlFor: `${ctx.props.idPrefix}-over-limit`,
                    className: 'input-label',
                  })}
                >
                  {ui.text($.t('admin.groups.form.maxReasoningEffortOverLimit'))}
                </label>
              }
              {
                <Select
                  {...ui.props({
                    'data-s-14dde5d78': '',
                    id: `${ctx.props.idPrefix}-over-limit`,
                    modelValue: ctx.props.overLimit,
                    options: $.overLimitOptions,
                    'aria-label': $.t('admin.groups.form.maxReasoningEffortOverLimit'),
                    searchable: false,
                    disabled: !ctx.props.maxEffort,
                    onUpdateModelValue: $.updateOverLimit,
                  })}
                />
              }
              {
                <p data-s-14dde5d78="" className="input-hint">
                  {ui.text($.t('admin.groups.form.maxReasoningEffortOverLimitHint'))}
                </p>
              }
            </div>
          }
          {
            <div data-s-14dde5d78="" className="reasoning-policy__mapping-section">
              {
                <div data-s-14dde5d78="" className="reasoning-policy__header">
                  {
                    <div data-s-14dde5d78="">
                      {
                        <label data-s-14dde5d78="" className="input-label reasoning-policy__label">
                          {ui.text($.t('admin.groups.form.reasoningEffortMappings'))}
                        </label>
                      }
                      {
                        <p data-s-14dde5d78="" className="input-hint reasoning-policy__hint">
                          {ui.text($.t('admin.groups.form.reasoningEffortMappingsHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-14dde5d78': '',
                        variant: 'outline',
                        size: 'sm',
                        type: 'button',
                        className: 'btn btn-secondary btn-sm reasoning-policy__add',
                        disabled: $.mappingCount >= $.maxMappings,
                        onClick: $.addMapping,
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-14dde5d78': '', name: 'plus', size: 'sm' })} />}{' '}
                      {ui.text($.t('admin.groups.form.addReasoningEffortMapping'))}
                    </LiquidButton>
                  }
                </div>
              }
              {
                <div
                  {...ui.dom({
                    'data-s-14dde5d78': '',
                    className: [
                      'reasoning-policy__counter',
                      {
                        'reasoning-policy__counter--limit': $.mappingCount >= $.maxMappings,
                      },
                    ],
                  })}
                >
                  {ui.text(
                    $.t('admin.groups.form.reasoningEffortMappingCount', {
                      count: $.mappingCount,
                      max: $.maxMappings,
                    }),
                  )}
                </div>
              }
              {$.showValidation && Object.values($.validationErrors).some((error) => error.limit) ? (
                <p data-s-14dde5d78="" className="reasoning-policy__error" role="alert">
                  {ui.text(
                    $.t('admin.groups.form.mappingLimit', {
                      max: $.maxMappings,
                    }),
                  )}
                </p>
              ) : null}
              {ctx.props.mappings.length > 0 ? (
                <div data-s-14dde5d78="" className="reasoning-policy__list">
                  {ui.list(ctx.props.mappings, (row) => (
                    <div key={row.id} data-s-14dde5d78="" className="reasoning-policy__row">
                      {
                        <div data-s-14dde5d78="" className="reasoning-policy__scope">
                          {
                            <div data-s-14dde5d78="" className="reasoning-policy__field">
                              {
                                <label
                                  {...ui.dom({
                                    'data-s-14dde5d78': '',
                                    htmlFor: `${ctx.props.idPrefix}-${row.id}-match-type`,
                                    className: 'input-label',
                                  })}
                                >
                                  {ui.text($.t('admin.groups.form.reasoningEffortMatchType'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    'data-s-14dde5d78': '',
                                    id: `${ctx.props.idPrefix}-${row.id}-match-type`,
                                    modelValue: row.match_type || '',
                                    options: $.matchTypeOptions,
                                    placeholder: $.t('admin.groups.form.reasoningEffortMatchTypePlaceholder'),
                                    error: $.showValidation && !!$.validationErrors[row.id]?.match_type,
                                    'aria-label': $.t('admin.groups.form.reasoningEffortMatchType'),
                                    searchable: false,
                                    clearable: true,
                                    onUpdateModelValue: ($event: any) => {
                                      $.updateMapping(row.id, 'match_type', $event)
                                    },
                                  })}
                                />
                              }
                              {$.showValidation && $.validationErrors[row.id]?.match_type ? (
                                <p data-s-14dde5d78="" className="reasoning-policy__error" role="alert">
                                  {ui.text($.mappingErrorText($.validationErrors[row.id]?.match_type))}
                                </p>
                              ) : null}
                            </div>
                          }
                          {
                            <div data-s-14dde5d78="" className="reasoning-policy__field">
                              {
                                <label
                                  {...ui.dom({
                                    'data-s-14dde5d78': '',
                                    htmlFor: `${ctx.props.idPrefix}-${row.id}-model`,
                                    className: 'input-label',
                                  })}
                                >
                                  {ui.text($.t('admin.groups.form.reasoningEffortModel'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom({
                                    'data-s-14dde5d78': '',
                                    id: `${ctx.props.idPrefix}-${row.id}-model`,
                                    value: row.model || '',
                                    type: 'text',
                                    maxLength: $.maxModelLength,
                                    autoComplete: 'off',
                                    className: [
                                      'input',
                                      {
                                        'reasoning-policy__input--error':
                                          $.showValidation && !!$.validationErrors[row.id]?.model,
                                      },
                                    ],
                                    placeholder: $.t('admin.groups.form.reasoningEffortModelPlaceholder'),
                                    'aria-label': $.t('admin.groups.form.reasoningEffortModel'),
                                    'aria-invalid': $.showValidation && !!$.validationErrors[row.id]?.model,
                                    onInput: ($event: any) => {
                                      $.onModelInput(row.id, $event)
                                    },
                                  })}
                                />
                              }
                              {$.showValidation && $.validationErrors[row.id]?.model ? (
                                <p data-s-14dde5d78="" className="reasoning-policy__error" role="alert">
                                  {ui.text($.mappingErrorText($.validationErrors[row.id]?.model))}
                                </p>
                              ) : null}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-14dde5d78="" className="reasoning-policy__rule">
                          {
                            <div data-s-14dde5d78="" className="reasoning-policy__field">
                              {
                                <label
                                  {...ui.dom({
                                    'data-s-14dde5d78': '',
                                    htmlFor: `${ctx.props.idPrefix}-${row.id}-from`,
                                    className: 'input-label',
                                  })}
                                >
                                  {ui.text($.t('admin.groups.form.reasoningEffortFrom'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    'data-s-14dde5d78': '',
                                    id: `${ctx.props.idPrefix}-${row.id}-from`,
                                    modelValue: row.from,
                                    options: $.reasoningEffortSourceOptions,
                                    placeholder: $.t('admin.groups.form.reasoningEffortFromPlaceholder'),
                                    error: $.showValidation && !!$.validationErrors[row.id]?.from,
                                    'aria-label': $.t('admin.groups.form.reasoningEffortFrom'),
                                    searchable: false,
                                    clearable: true,
                                    onUpdateModelValue: ($event: any) => {
                                      $.updateMapping(row.id, 'from', $event)
                                    },
                                  })}
                                />
                              }
                              {$.showValidation && $.validationErrors[row.id]?.from ? (
                                <p data-s-14dde5d78="" className="reasoning-policy__error" role="alert">
                                  {ui.text($.mappingErrorText($.validationErrors[row.id]?.from))}
                                </p>
                              ) : null}
                            </div>
                          }
                          {
                            <div data-s-14dde5d78="" className="reasoning-policy__arrow" aria-hidden="true">
                              {
                                <Icon
                                  {...ui.props({ 'data-s-14dde5d78': '', name: 'arrowRight', size: 'sm' })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-14dde5d78="" className="reasoning-policy__field">
                              {
                                <label
                                  {...ui.dom({
                                    'data-s-14dde5d78': '',
                                    htmlFor: `${ctx.props.idPrefix}-${row.id}-to`,
                                    className: 'input-label',
                                  })}
                                >
                                  {ui.text($.t('admin.groups.form.reasoningEffortTo'))}
                                </label>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    'data-s-14dde5d78': '',
                                    id: `${ctx.props.idPrefix}-${row.id}-to`,
                                    modelValue: row.to,
                                    options: $.reasoningEffortOptions,
                                    placeholder: $.t('admin.groups.form.reasoningEffortToPlaceholder'),
                                    error: $.showValidation && !!$.validationErrors[row.id]?.to,
                                    'aria-label': $.t('admin.groups.form.reasoningEffortTo'),
                                    searchable: false,
                                    clearable: true,
                                    onUpdateModelValue: ($event: any) => {
                                      $.updateMapping(row.id, 'to', $event)
                                    },
                                  })}
                                />
                              }
                              {$.showValidation && $.validationErrors[row.id]?.to ? (
                                <p data-s-14dde5d78="" className="reasoning-policy__error" role="alert">
                                  {ui.text($.mappingErrorText($.validationErrors[row.id]?.to))}
                                </p>
                              ) : null}
                            </div>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-14dde5d78': '',
                                variant: 'ghost',
                                type: 'button',
                                className: 'btn btn-ghost btn-icon reasoning-policy__remove',
                                title: $.t('admin.groups.form.removeReasoningEffortMapping'),
                                'aria-label': $.t('admin.groups.form.removeReasoningEffortMapping'),
                                onClick: () => {
                                  $.removeMapping(row.id)
                                },
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-14dde5d78': '', name: 'trash', size: 'sm' })} />}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ))}
                </div>
              ) : null}
            </div>
          }
        </section>
      ),
      { handle: exposedHandle },
    )
  },
)
