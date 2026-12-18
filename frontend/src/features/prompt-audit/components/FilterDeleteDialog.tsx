import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import type { PromptDeletePreview, PromptEventFilters } from '../types'
import {
  DELETE_RANGE_PRESETS,
  cloneData,
  emptyEventFilters,
  hasExplicitDeleteRange,
  resolveDeleteRangeFilters,
  type DeleteRangePreset,
} from '../viewModel'

import * as ui from '@/ui/view'

export default ui.view(
  'FilterDeleteDialog',
  ['show', 'initialFilters', 'preview', 'previewing', 'deleting'],
  ['onClose', 'onPreview', 'onConfirm', 'onCriteriaChange'],
  ['show', 'previewing', 'deleting'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      initialFilters: PromptEventFilters
      preview: PromptDeletePreview | null
      previewing: boolean
      deleting: boolean
    }>()
    const emit = ctx.events<{
      (event: 'close'): void
      (event: 'preview', value: PromptEventFilters): void
      (event: 'confirm', value: PromptEventFilters): void
      (event: 'criteria-change'): void
    }>()
    const { t, locale } = useI18n()

    const preset = ref<DeleteRangePreset>('7d')
    const local = reactive<PromptEventFilters>(emptyEventFilters())

    watch(
      () => props.show,
      (visible) => {
        if (!visible) return
        const initial = cloneData(props.initialFilters)
        // Only inherit an explicit list-filter range; otherwise default to the
        // seven-day preset so a careless click can never target everything.
        preset.value = hasExplicitDeleteRange(initial) ? 'custom' : '7d'
        Object.assign(local, initial)
      },
      { immediate: true },
    )

    const canPreview = computed(() => preset.value !== 'custom' || hasExplicitDeleteRange(local))

    // One-click flow: a valid criteria selection is enough to confirm — the parent
    // mints the server-side confirmation token on the fly. The button stays
    // disabled only when the range is invalid, work is in flight, or a fresh
    // preview already proved there is nothing to delete.
    const confirmDisabled = computed(
      () =>
        !canPreview.value ||
        props.previewing ||
        props.deleting ||
        (props.preview !== null && props.preview.matched_count === 0),
    )
    const confirmDisabledReason = computed(() => {
      if (props.previewing || props.deleting) return ''
      if (!canPreview.value) return 'admin.promptAudit.events.filterDeleteConfirmInvalidRange'
      if (props.preview && props.preview.matched_count === 0)
        return 'admin.promptAudit.events.filterDeleteConfirmNoMatches'
      return ''
    })

    function criteriaChanged() {
      emit('criteria-change')
    }
    function requestPreview() {
      if (!canPreview.value) return
      emit('preview', resolveDeleteRangeFilters(local, preset.value))
    }
    function requestConfirm() {
      if (confirmDisabled.value) return
      emit('confirm', resolveDeleteRangeFilters(local, preset.value))
    }
    function formatDate(value: string): string {
      return formatDateWithOptions(
        new Date(value),
        { dateStyle: 'medium', timeStyle: 'medium' },
        locale.value,
      )
    }

    const $ = ui.bindings({
      t,
      confirmDisabledReason,
      canPreview,
      requestPreview,
      confirmDisabled,
      requestConfirm,
      DELETE_RANGE_PRESETS,
      criteriaChanged,
      preset,
      local,
      formatDate,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.promptAudit.events.filterDeleteDialogTitle'),
          width: 'wide',
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div className="features-prompt-audit-components-filter-delete-dialog__panel-6">
                {$.confirmDisabledReason ? (
                  <p
                    className="features-prompt-audit-components-filter-delete-dialog__description-7"
                    data-test="confirm-disabled-reason"
                  >
                    {ui.text($.t($.confirmDisabledReason))}
                  </p>
                ) : null}
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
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
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      disabled: !$.canPreview || ctx.props.previewing || ctx.props.deleting,
                      'data-test': 'run-delete-preview',
                      onClick: $.requestPreview,
                    })}
                  >
                    {ui.text(
                      ctx.props.previewing
                        ? $.t('admin.promptAudit.events.filterDeletePreviewing')
                        : $.t('admin.promptAudit.events.filterDeletePreviewAction'),
                    )}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'destructive',
                      type: 'button',
                      className: 'btn btn-danger',
                      disabled: $.confirmDisabled,
                      title: $.confirmDisabledReason ? $.t($.confirmDisabledReason) : undefined,
                      'data-test': 'confirm-filter-delete',
                      onClick: $.requestConfirm,
                    })}
                  >
                    {ui.text(
                      ctx.props.deleting
                        ? $.t('common.submitting')
                        : $.t('admin.promptAudit.events.confirmFilterDelete'),
                    )}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {
          <div className="features-prompt-audit-components-filter-delete-dialog__panel">
            {
              <p className="features-prompt-audit-components-filter-delete-dialog__description">
                {ui.text($.t('admin.promptAudit.events.filterDeleteDialogDesc'))}
              </p>
            }
            {
              <fieldset>
                {
                  <legend className="features-prompt-audit-components-filter-delete-dialog__legend">
                    {ui.text($.t('admin.promptAudit.events.filterTimeRange'))}
                  </legend>
                }
                {
                  <div
                    {...ui.dom({
                      className: 'features-prompt-audit-components-filter-delete-dialog__panel-2',
                      role: 'radiogroup',
                      'aria-label': $.t('admin.promptAudit.events.filterTimeRange'),
                    })}
                  >
                    {ui.list($.DELETE_RANGE_PRESETS, (option) => (
                      <label
                        key={option.id}
                        className="features-prompt-audit-components-filter-delete-dialog__label"
                      >
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'radio',
                                name: 'prompt-delete-range',
                                value: option.id,
                                className: 'features-prompt-audit-components-filter-delete-dialog__field',
                                'data-test': `range-preset-${option.id}`,
                                onNativeChange: $.criteriaChanged,
                              },
                              ui.control(
                                'input',
                                'radio',
                                $.preset,
                                ($next: any) => {
                                  $.preset = $next
                                },
                                [],
                                option.id,
                              ),
                            )}
                          />
                        }
                        {
                          <span className="features-prompt-audit-components-filter-delete-dialog__text">
                            {ui.text($.t(`admin.promptAudit.events.timePresets.${option.id}`))}
                          </span>
                        }
                      </label>
                    ))}
                  </div>
                }
                {
                  <p className="features-prompt-audit-components-filter-delete-dialog__description-2">
                    {ui.text($.t('admin.promptAudit.events.filterTimeRangeHint'))}
                  </p>
                }
                {$.preset === 'custom' ? (
                  <div
                    className="features-prompt-audit-components-filter-delete-dialog__panel-3"
                    data-test="custom-range"
                  >
                    {
                      <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                        {<span>{ui.text($.t('admin.promptAudit.events.startAt'))}</span>}
                        {
                          <DateTimePicker
                            {...ui.props({
                              type: 'datetime-local',
                              className:
                                'features-prompt-audit-components-filter-delete-dialog__field-2 input',
                              'aria-label': $.t('admin.promptAudit.events.startAt'),
                              onChange: $.criteriaChanged,
                              modelValue: $.local.start_at,
                              onUpdateModelValue: ($next: any) => {
                                $.local.start_at = $next
                              },
                            })}
                          />
                        }
                      </label>
                    }
                    {
                      <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                        {<span>{ui.text($.t('admin.promptAudit.events.endAt'))}</span>}
                        {
                          <DateTimePicker
                            {...ui.props({
                              type: 'datetime-local',
                              className:
                                'features-prompt-audit-components-filter-delete-dialog__field-2 input',
                              'aria-label': $.t('admin.promptAudit.events.endAt'),
                              onChange: $.criteriaChanged,
                              modelValue: $.local.end_at,
                              onUpdateModelValue: ($next: any) => {
                                $.local.end_at = $next
                              },
                            })}
                          />
                        }
                      </label>
                    }
                    {!$.canPreview ? (
                      <p className="features-prompt-audit-components-filter-delete-dialog__description-3">
                        {ui.text($.t('admin.promptAudit.events.customRangeInvalid'))}
                      </p>
                    ) : null}
                  </div>
                ) : null}
              </fieldset>
            }
            {
              <div className="features-prompt-audit-components-filter-delete-dialog__panel-4">
                {
                  <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                    {<span>{ui.text($.t('admin.promptAudit.events.decision'))}</span>}
                    {
                      <Select
                        {...ui.props({
                          className: 'features-prompt-audit-components-filter-delete-dialog__field-2',
                          'aria-label': $.t('admin.promptAudit.events.decision'),
                          'data-test': 'delete-decision',
                          options: [
                            {
                              value: '',
                              label: $.t('common.all'),
                            },
                            {
                              value: 'pass',
                              label: $.t('admin.promptAudit.decisions.pass'),
                            },
                            {
                              value: 'flag',
                              label: $.t('admin.promptAudit.decisions.flag'),
                            },
                            {
                              value: 'critical',
                              label: $.t('admin.promptAudit.decisions.critical'),
                            },
                          ],
                          onChange: $.criteriaChanged,
                          modelValue: $.local.decision,
                          onUpdateModelValue: ($next: any) => {
                            $.local.decision = $next
                          },
                        })}
                      />
                    }
                  </label>
                }
                {
                  <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                    {<span>{ui.text($.t('admin.promptAudit.events.risk'))}</span>}
                    {
                      <Select
                        {...ui.props({
                          className: 'features-prompt-audit-components-filter-delete-dialog__field-2',
                          'aria-label': $.t('admin.promptAudit.events.risk'),
                          'data-test': 'delete-risk',
                          options: [
                            {
                              value: '',
                              label: $.t('common.all'),
                            },
                            {
                              value: 'low',
                              label: $.t('admin.promptAudit.riskLevels.low'),
                            },
                            {
                              value: 'medium',
                              label: $.t('admin.promptAudit.riskLevels.medium'),
                            },
                            {
                              value: 'high',
                              label: $.t('admin.promptAudit.riskLevels.high'),
                            },
                            {
                              value: 'critical',
                              label: $.t('admin.promptAudit.riskLevels.critical'),
                            },
                          ],
                          onChange: $.criteriaChanged,
                          modelValue: $.local.risk_level,
                          onUpdateModelValue: ($next: any) => {
                            $.local.risk_level = $next
                          },
                        })}
                      />
                    }
                  </label>
                }
              </div>
            }
            {
              <details
                className="features-prompt-audit-components-filter-delete-dialog__details"
                data-test="more-conditions"
              >
                {
                  <summary className="features-prompt-audit-components-filter-delete-dialog__summary">
                    {ui.text($.t('admin.promptAudit.events.moreConditions'))}
                  </summary>
                }
                {
                  <div className="features-prompt-audit-components-filter-delete-dialog__panel-3">
                    {
                      <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                        {<span>{ui.text($.t('admin.promptAudit.events.endpoint'))}</span>}
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className:
                                  'features-prompt-audit-components-filter-delete-dialog__field-2 input',
                                'aria-label': $.t('admin.promptAudit.events.endpoint'),
                                onInput: $.criteriaChanged,
                              },
                              ui.control(
                                'input',
                                'text',
                                $.local.endpoint,
                                ($next: any) => {
                                  $.local.endpoint = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </label>
                    }
                    {
                      <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                        {<span>{ui.text($.t('admin.promptAudit.events.keyword'))}</span>}
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className:
                                  'features-prompt-audit-components-filter-delete-dialog__field-2 input',
                                'aria-label': $.t('admin.promptAudit.events.keyword'),
                                onInput: $.criteriaChanged,
                              },
                              ui.control(
                                'input',
                                'text',
                                $.local.keyword,
                                ($next: any) => {
                                  $.local.keyword = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </label>
                    }
                    {
                      <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                        {<span>{ui.text($.t('admin.promptAudit.events.groupId'))}</span>}
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className:
                                  'features-prompt-audit-components-filter-delete-dialog__field-2 input',
                                'aria-label': $.t('admin.promptAudit.events.groupId'),
                                onInput: $.criteriaChanged,
                              },
                              ui.control(
                                'input',
                                'text',
                                $.local.group_id,
                                ($next: any) => {
                                  $.local.group_id = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </label>
                    }
                    {
                      <label className="features-prompt-audit-components-filter-delete-dialog__label-2">
                        {<span>{ui.text($.t('admin.promptAudit.events.userId'))}</span>}
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className:
                                  'features-prompt-audit-components-filter-delete-dialog__field-2 input',
                                'aria-label': $.t('admin.promptAudit.events.userId'),
                                onInput: $.criteriaChanged,
                              },
                              ui.control(
                                'input',
                                'text',
                                $.local.user_id,
                                ($next: any) => {
                                  $.local.user_id = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </label>
                    }
                  </div>
                }
              </details>
            }
            {ctx.props.preview ? (
              <div
                className="features-prompt-audit-components-filter-delete-dialog__panel-5"
                data-test="delete-preview-result"
              >
                {
                  <p className="features-prompt-audit-components-filter-delete-dialog__description-4">
                    {ui.text(
                      $.t('admin.promptAudit.events.filterDeleteCount', {
                        count: ctx.props.preview.matched_count,
                      }),
                    )}
                  </p>
                }
                {
                  <dl className="features-prompt-audit-components-filter-delete-dialog__dl">
                    {<dt>{ui.text($.t('admin.promptAudit.events.snapshotMax'))}</dt>}
                    {<dd>{ui.text(ctx.props.preview.snapshot_max_id)}</dd>}
                    {<dt>{ui.text($.t('admin.promptAudit.events.filterHash'))}</dt>}
                    {
                      <dd className="features-prompt-audit-components-filter-delete-dialog__dd">
                        {ui.text(ctx.props.preview.filter_hash)}
                      </dd>
                    }
                    {<dt>{ui.text($.t('admin.promptAudit.events.expiresAt'))}</dt>}
                    {<dd>{ui.text($.formatDate(ctx.props.preview.expires_at))}</dd>}
                  </dl>
                }
                {
                  <p className="features-prompt-audit-components-filter-delete-dialog__description-5">
                    {ui.text($.t('admin.promptAudit.events.filterDeleteWarning'))}
                  </p>
                }
              </div>
            ) : (
              <p
                className="features-prompt-audit-components-filter-delete-dialog__description-6"
                data-test="delete-preview-empty"
              >
                {ui.text($.t('admin.promptAudit.events.filterDeleteNeedPreview'))}
              </p>
            )}
          </div>
        }
      </BaseDialog>
    )
  },
)
