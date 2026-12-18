import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import { extractApiErrorMessage } from '@/utils/apiError'
import type { BatchUpdateUserLimitsRequest } from '@/api/admin/users'
import type { UserLevelRule } from '@/api/admin/users'
import { useAppStore } from '@/stores/app'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Toggle from '@/components/common/Toggle'
import './BulkEditUserModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'BulkEditUserModal',
  ['show', 'selectedIds'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      selectedIds: string[]
    }>()

    const emit = ctx.events<{
      close: []
      success: [affected: number]
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()
    const enableConcurrency = ref(false)
    const enableRPMLimit = ref(false)
    const concurrencyValue = ref<string | number>('')
    const rpmLimitValue = ref<string | number>('')
    const submitting = ref(false)
    const MAX_BATCH_USER_IDS = 500
    const enableLevelRules = ref(false)
    const levelRuleOperation = ref<'add' | 'remove' | 'replace'>('replace')
    const selectedLevelRuleIDs = ref<string[]>([])
    const levelRules = ref<UserLevelRule[]>([])
    const levelRulesLoading = ref(false)
    const levelRuleOperationOptions = computed(() => [
      { value: 'remove', label: t('admin.users.levels.removeOperation') },
      { value: 'replace', label: t('admin.users.levels.replaceOperation') },
    ])

    function toggleLevelRule(ruleID: string, checked: boolean) {
      if (checked) selectedLevelRuleIDs.value = [ruleID]
    }

    const parseLimit = (value: string | number): number | null | undefined => {
      const trimmed = String(value).trim()
      if (!trimmed) return undefined
      const parsed = Number(trimmed)
      if (!Number.isInteger(parsed) || parsed < 0) return null
      return parsed
    }

    const parsedConcurrency = computed(() =>
      enableConcurrency.value ? parseLimit(concurrencyValue.value) : undefined,
    )
    const parsedRPMLimit = computed(() =>
      enableRPMLimit.value ? parseLimit(rpmLimitValue.value) : undefined,
    )
    const hasInvalidValue = computed(() => parsedConcurrency.value === null || parsedRPMLimit.value === null)
    const hasUpdate = computed(
      () =>
        (parsedConcurrency.value !== undefined && parsedConcurrency.value !== null) ||
        (parsedRPMLimit.value !== undefined && parsedRPMLimit.value !== null) ||
        enableLevelRules.value,
    )
    const levelRulesSelectionValid = computed(
      () => !enableLevelRules.value || (!levelRulesLoading.value && selectedLevelRuleIDs.value.length === 1),
    )
    const selectionTooLarge = computed(() => props.selectedIds.length > MAX_BATCH_USER_IDS)
    const canSubmit = computed(
      () =>
        props.selectedIds.length > 0 &&
        !selectionTooLarge.value &&
        hasUpdate.value &&
        levelRulesSelectionValid.value &&
        !hasInvalidValue.value &&
        !submitting.value,
    )

    const reset = () => {
      enableConcurrency.value = false
      enableRPMLimit.value = false
      concurrencyValue.value = ''
      rpmLimitValue.value = ''
      enableLevelRules.value = false
      levelRuleOperation.value = 'replace'
      selectedLevelRuleIDs.value = []
      submitting.value = false
    }

    async function loadLevelRules() {
      levelRulesLoading.value = true
      try {
        levelRules.value = await adminAPI.users.listLevelRules()
      } catch {
        levelRules.value = []
      } finally {
        levelRulesLoading.value = false
      }
    }

    watch(
      () => props.show,
      (show) => {
        if (show) {
          reset()
          void loadLevelRules()
        }
      },
    )

    const handleSubmit = async () => {
      if (!canSubmit.value) return

      const request: BatchUpdateUserLimitsRequest = {
        user_ids: [...props.selectedIds],
        all: false,
      }
      const fields: string[] = []
      if (parsedConcurrency.value !== undefined && parsedConcurrency.value !== null) {
        request.concurrency = parsedConcurrency.value
        fields.push(t('admin.users.bulkLimits.concurrencyValue', { value: parsedConcurrency.value }))
      }
      if (parsedRPMLimit.value !== undefined && parsedRPMLimit.value !== null) {
        request.rpm_limit = parsedRPMLimit.value
        fields.push(
          parsedRPMLimit.value === 0
            ? t('admin.users.bulkLimits.rpmUnlimitedValue')
            : t('admin.users.bulkLimits.rpmValue', { value: parsedRPMLimit.value }),
        )
      }
      if (enableLevelRules.value) {
        fields.push(t(`admin.users.levels.${levelRuleOperation.value}Operation`))
      }

      const confirmed = window.confirm(
        t('admin.users.bulkLimits.confirm', {
          count: props.selectedIds.length,
          fields: fields.join(', '),
        }),
      )
      if (!confirmed) return

      submitting.value = true
      try {
        let affected = 0
        if (parsedConcurrency.value !== undefined || parsedRPMLimit.value !== undefined) {
          const result = await adminAPI.users.batchUpdateLimits(request)
          affected = result.affected
        }
        if (enableLevelRules.value) {
          const ruleResult = await adminAPI.users.batchAssignLevelRules({
            user_ids: [...props.selectedIds],
            rule_ids: [...selectedLevelRuleIDs.value],
            operation: levelRuleOperation.value,
          })
          affected = Math.max(affected, ruleResult.affected)
        }
        appStore.showSuccess(t('admin.users.bulkLimits.success', { count: affected }))
        emit('success', affected)
        emit('close')
      } catch (error: any) {
        appStore.showError(extractApiErrorMessage(error, t('admin.users.bulkLimits.failed')))
      } finally {
        submitting.value = false
      }
    }

    const $ = ui.bindings({
      t,
      emit,
      canSubmit,
      submitting,
      handleSubmit,
      enableConcurrency,
      concurrencyValue,
      enableRPMLimit,
      rpmLimitValue,
      parsedRPMLimit,
      enableLevelRules,
      levelRuleOperationOptions,
      levelRuleOperation,
      levelRulesLoading,
      levelRules,
      selectedLevelRuleIDs,
      toggleLevelRule,
      hasInvalidValue,
      MAX_BATCH_USER_IDS,
      selectionTooLarge,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-52f53f666': '',
          show: ctx.props.show,
          title: $.t('admin.users.bulkLimits.title'),
          width: 'normal',
          onClose: () => {
            $.emit('close')
          },
          slots: {
            footer: () => (
              <div data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__panel-4">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-52f53f666': '',
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      onClick: () => {
                        $.emit('close')
                      },
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <button
                    {...ui.dom({
                      'data-s-52f53f666': '',
                      type: 'submit',
                      form: 'bulk-edit-user-limits-form',
                      className: 'btn btn-primary',
                      disabled: !$.canSubmit,
                      'data-test': 'submit',
                    })}
                  >
                    {ui.text(
                      $.submitting
                        ? $.t('admin.users.bulkLimits.applying')
                        : $.t('admin.users.bulkLimits.apply'),
                    )}
                  </button>
                }
              </div>
            ),
          },
        })}
      >
        {
          <form
            {...ui.dom({
              'data-s-52f53f666': '',
              id: 'bulk-edit-user-limits-form',
              className: 'components-admin-user-bulk-edit-user-modal__form',
              onSubmit: ui.event(['prevent'], $.handleSubmit),
            })}
          >
            {
              <p data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__description">
                {ui.text(
                  $.t('admin.users.bulkLimits.selectedCount', {
                    count: ctx.props.selectedIds.length,
                  }),
                )}
              </p>
            }
            {
              <div data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__panel">
                {
                  <div data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__panel-2">
                    {
                      <div
                        data-s-52f53f666=""
                        className="components-admin-user-bulk-edit-user-modal__panel-3"
                      >
                        {
                          <label
                            data-s-52f53f666=""
                            htmlFor="bulk-concurrency"
                            className="components-admin-user-bulk-edit-user-modal__label input-label"
                          >
                            {ui.text($.t('admin.users.columns.concurrency'))}
                          </label>
                        }
                        {
                          <Toggle
                            {...ui.props({
                              'data-s-52f53f666': '',
                              'aria-label': $.t('admin.users.bulkLimits.enableConcurrency'),
                              'data-test': 'enable-concurrency',
                              modelValue: $.enableConcurrency,
                              onUpdateModelValue: ($next: any) => {
                                $.enableConcurrency = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {$.enableConcurrency ? (
                      <input
                        {...ui.dom(
                          {
                            'data-s-52f53f666': '',
                            id: 'bulk-concurrency',
                            type: 'number',
                            min: '0',
                            step: '1',
                            className: 'input',
                            'data-test': 'concurrency-input',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.concurrencyValue,
                            ($next: any) => {
                              $.concurrencyValue = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    ) : null}
                  </div>
                }
                {
                  <div data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__panel-2">
                    {
                      <div
                        data-s-52f53f666=""
                        className="components-admin-user-bulk-edit-user-modal__panel-3"
                      >
                        {
                          <label
                            data-s-52f53f666=""
                            htmlFor="bulk-rpm-limit"
                            className="components-admin-user-bulk-edit-user-modal__label input-label"
                          >
                            {ui.text($.t('admin.users.form.rpmLimit'))}
                          </label>
                        }
                        {
                          <Toggle
                            {...ui.props({
                              'data-s-52f53f666': '',
                              'aria-label': $.t('admin.users.bulkLimits.enableRPMLimit'),
                              'data-test': 'enable-rpm-limit',
                              modelValue: $.enableRPMLimit,
                              onUpdateModelValue: ($next: any) => {
                                $.enableRPMLimit = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {$.enableRPMLimit ? (
                      <div data-s-52f53f666="">
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-52f53f666': '',
                                id: 'bulk-rpm-limit',
                                type: 'number',
                                min: '0',
                                step: '1',
                                className: 'input',
                                'data-test': 'rpm-limit-input',
                              },
                              ui.control(
                                'input',
                                'number',
                                $.rpmLimitValue,
                                ($next: any) => {
                                  $.rpmLimitValue = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {$.parsedRPMLimit === 0 ? (
                          <p data-s-52f53f666="" className="input-hint">
                            {ui.text($.t('admin.users.bulkLimits.unlimited'))}
                          </p>
                        ) : null}
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            }
            {
              <section data-s-52f53f666="" className="bulk-edit-user-modal__level-rules">
                {
                  <div data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__panel-3">
                    {
                      <label
                        data-s-52f53f666=""
                        id="bulk-level-rules-label"
                        className="components-admin-user-bulk-edit-user-modal__label input-label"
                      >
                        {ui.text($.t('admin.users.levels.assignedRules'))}
                      </label>
                    }
                    {
                      <Toggle
                        {...ui.props({
                          'data-s-52f53f666': '',
                          'aria-label': $.t('admin.users.levels.enableBulk'),
                          'data-test': 'enable-level-rules',
                          modelValue: $.enableLevelRules,
                          onUpdateModelValue: ($next: any) => {
                            $.enableLevelRules = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
                {$.enableLevelRules ? (
                  <div data-s-52f53f666="" className="bulk-edit-user-modal__level-fields">
                    {
                      <Select
                        {...ui.props({
                          'data-s-52f53f666': '',
                          options: $.levelRuleOperationOptions,
                          'aria-label': $.t('admin.users.levels.enableBulk'),
                          'data-test': 'level-rule-operation',
                          modelValue: $.levelRuleOperation,
                          onUpdateModelValue: ($next: any) => {
                            $.levelRuleOperation = $next
                          },
                        })}
                      />
                    }
                    {
                      <div
                        {...ui.dom({
                          'data-s-52f53f666': '',
                          className: 'bulk-edit-user-modal__rule-list',
                          role: 'group',
                          'aria-labelledby': 'bulk-level-rules-label',
                          'aria-busy': $.levelRulesLoading,
                        })}
                      >
                        {$.levelRulesLoading ? (
                          <p data-s-52f53f666="" className="bulk-edit-user-modal__rule-empty">
                            {ui.text($.t('common.loading'))}
                          </p>
                        ) : $.levelRules.length === 0 ? (
                          <p data-s-52f53f666="" className="bulk-edit-user-modal__rule-empty">
                            {ui.text($.t('admin.users.levels.empty'))}
                          </p>
                        ) : null}
                        {ui.list($.levelRules, (rule) => (
                          <label key={rule.id} data-s-52f53f666="" className="bulk-edit-user-modal__rule">
                            {
                              <input
                                {...ui.dom({
                                  'data-s-52f53f666': '',
                                  type: 'radio',
                                  name: 'bulk-user-level-rule',
                                  value: rule.id,
                                  checked: $.selectedLevelRuleIDs.includes(rule.id),
                                  disabled: $.levelRulesLoading || !rule.enabled,
                                  onNativeChange: ($event: any) => {
                                    $.toggleLevelRule(rule.id, ($event.target as HTMLInputElement).checked)
                                  },
                                })}
                              />
                            }
                            {
                              <span data-s-52f53f666="" className="bulk-edit-user-modal__rule-name">
                                {ui.text(rule.name)}
                              </span>
                            }
                            {
                              <span data-s-52f53f666="" className="bulk-edit-user-modal__rule-window">
                                {ui.text(rule.window_days)}
                                {'d'}
                              </span>
                            }
                          </label>
                        ))}
                      </div>
                    }
                    {
                      <p data-s-52f53f666="" className="input-hint">
                        {ui.text($.t('admin.users.levels.assignmentHint'))}
                      </p>
                    }
                  </div>
                ) : null}
              </section>
            }
            {$.hasInvalidValue ? (
              <p data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__description-2">
                {ui.text($.t('admin.users.bulkLimits.nonNegativeInteger'))}
              </p>
            ) : null}
            {$.selectionTooLarge ? (
              <p data-s-52f53f666="" className="components-admin-user-bulk-edit-user-modal__description-2">
                {ui.text(
                  $.t('admin.users.bulkLimits.selectionLimit', {
                    max: $.MAX_BATCH_USER_IDS,
                  }),
                )}
              </p>
            ) : null}
          </form>
        }
      </BaseDialog>
    )
  },
)
