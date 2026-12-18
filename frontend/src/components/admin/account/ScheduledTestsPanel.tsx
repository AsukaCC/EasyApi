import { LiquidButton } from '@/components/liquid'
import { ref, reactive, watch, onBeforeUnmount } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import HelpTooltip from '@/components/common/HelpTooltip'
import Select, { type SelectOption } from '@/components/common/Select'
import Input from '@/components/common/Input'
import Toggle from '@/components/common/Toggle'
import { Icon } from '@/components/icons'
import { adminAPI } from '@/api/admin'
import { useAppStore } from '@/stores/app'
import { formatDateTime } from '@/utils/format'
import type { ScheduledTestPlan, ScheduledTestResult } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'ScheduledTestsPanel',
  ['show', 'accountId', 'modelOptions'],
  ['onClose'],
  ['show'],
  (ctx) => {
    const { t } = useI18n()
    const appStore = useAppStore()

    const props = ctx.inputs<{
      show: boolean
      accountId: string | null
      modelOptions: SelectOption[]
    }>()

    const emit = ctx.events<{
      (e: 'close'): void
    }>()

    // State
    const loading = ref(false)
    const creating = ref(false)
    const loadingResults = ref(false)
    const plans = ref<ScheduledTestPlan[]>([])
    const results = ref<ScheduledTestResult[]>([])
    const expandedPlanId = ref<string | null>(null)
    let resultsRequestId = 0
    watch(
      expandedPlanId,
      () => {
        resultsRequestId++
        results.value = []
        loadingResults.value = false
      },
      { flush: 'sync' },
    )
    onBeforeUnmount(() => {
      resultsRequestId++
    })
    const expandedResultIds = reactive(new Set<string>())
    const showAddForm = ref(false)
    const showDeleteConfirm = ref(false)
    const deletingPlan = ref<ScheduledTestPlan | null>(null)
    const editingPlanId = ref<string | null>(null)
    const updating = ref(false)
    const editForm = reactive({
      model_id: '' as string,
      cron_expression: '' as string,
      max_results: '100' as string,
      enabled: true,
      auto_recover: false,
    })

    const newPlan = reactive({
      model_id: '' as string,
      cron_expression: '' as string,
      max_results: '100' as string,
      enabled: true,
      auto_recover: false,
    })

    const resetNewPlan = () => {
      newPlan.model_id = ''
      newPlan.cron_expression = ''
      newPlan.max_results = '100'
      newPlan.enabled = true
      newPlan.auto_recover = false
    }

    // Load plans when dialog opens
    watch(
      () => props.show,
      async (visible) => {
        if (visible && props.accountId) {
          await loadPlans()
        } else {
          plans.value = []
          results.value = []
          expandedPlanId.value = null
          expandedResultIds.clear()
          showAddForm.value = false
          showDeleteConfirm.value = false
        }
      },
    )

    const loadPlans = async () => {
      if (!props.accountId) return
      loading.value = true
      try {
        plans.value = await adminAPI.scheduledTests.listByAccount(props.accountId)
      } catch (error: any) {
        appStore.showError(error?.message || 'Failed to load plans')
      } finally {
        loading.value = false
      }
    }

    const handleCreate = async () => {
      if (!props.accountId || !newPlan.model_id || !newPlan.cron_expression) return
      creating.value = true
      try {
        const maxResults = Number(newPlan.max_results) || 100
        await adminAPI.scheduledTests.create({
          account_id: props.accountId,
          model_id: newPlan.model_id,
          cron_expression: newPlan.cron_expression,
          enabled: newPlan.enabled,
          max_results: maxResults,
          auto_recover: newPlan.auto_recover,
        })
        appStore.showSuccess(t('admin.scheduledTests.createSuccess'))
        showAddForm.value = false
        resetNewPlan()
        await loadPlans()
      } catch (error: any) {
        appStore.showError(error?.message || 'Failed to create plan')
      } finally {
        creating.value = false
      }
    }

    const handleToggleEnabled = async (plan: ScheduledTestPlan, enabled: boolean) => {
      try {
        const updated = await adminAPI.scheduledTests.update(plan.id, { enabled })
        const index = plans.value.findIndex((p) => p.id === plan.id)
        if (index !== -1) {
          plans.value[index] = updated
        }
        appStore.showSuccess(t('admin.scheduledTests.updateSuccess'))
      } catch (error: any) {
        appStore.showError(error?.message || 'Failed to update plan')
      }
    }

    const startEdit = (plan: ScheduledTestPlan) => {
      editingPlanId.value = plan.id
      editForm.model_id = plan.model_id
      editForm.cron_expression = plan.cron_expression
      editForm.max_results = String(plan.max_results)
      editForm.enabled = plan.enabled
      editForm.auto_recover = plan.auto_recover
    }

    const cancelEdit = () => {
      editingPlanId.value = null
    }

    const handleEdit = async () => {
      if (!editingPlanId.value || !editForm.model_id || !editForm.cron_expression) return
      updating.value = true
      try {
        const updated = await adminAPI.scheduledTests.update(editingPlanId.value, {
          model_id: editForm.model_id,
          cron_expression: editForm.cron_expression,
          max_results: Number(editForm.max_results) || 100,
          enabled: editForm.enabled,
          auto_recover: editForm.auto_recover,
        })
        const index = plans.value.findIndex((p) => p.id === editingPlanId.value)
        if (index !== -1) {
          plans.value[index] = updated
        }
        appStore.showSuccess(t('admin.scheduledTests.updateSuccess'))
        editingPlanId.value = null
      } catch (error: any) {
        appStore.showError(error?.message || 'Failed to update plan')
      } finally {
        updating.value = false
      }
    }

    const confirmDeletePlan = (plan: ScheduledTestPlan) => {
      deletingPlan.value = plan
      showDeleteConfirm.value = true
    }

    const handleDelete = async () => {
      if (!deletingPlan.value) return
      try {
        await adminAPI.scheduledTests.delete(deletingPlan.value.id)
        appStore.showSuccess(t('admin.scheduledTests.deleteSuccess'))
        plans.value = plans.value.filter((p) => p.id !== deletingPlan.value!.id)
        if (expandedPlanId.value === deletingPlan.value.id) {
          expandedPlanId.value = null
          results.value = []
        }
      } catch (error: any) {
        appStore.showError(error?.message || 'Failed to delete plan')
      } finally {
        showDeleteConfirm.value = false
        deletingPlan.value = null
      }
    }

    const toggleExpand = async (planId: string) => {
      if (expandedPlanId.value === planId) {
        expandedPlanId.value = null
        results.value = []
        expandedResultIds.clear()
        return
      }

      expandedPlanId.value = planId
      expandedResultIds.clear()
      loadingResults.value = true
      const requestId = resultsRequestId
      try {
        const data = await adminAPI.scheduledTests.listResults(planId, 20)
        if (requestId !== resultsRequestId) return
        results.value = data
      } catch (error: any) {
        if (requestId !== resultsRequestId) return
        appStore.showError(error?.message || 'Failed to load results')
        results.value = []
      } finally {
        if (requestId === resultsRequestId) loadingResults.value = false
      }
    }

    const toggleResultDetail = (resultId: string) => {
      if (expandedResultIds.has(resultId)) {
        expandedResultIds.delete(resultId)
      } else {
        expandedResultIds.add(resultId)
      }
    }

    const $ = ui.bindings({
      t,
      emit,
      showAddForm,
      newPlan,
      resetNewPlan,
      handleCreate,
      creating,
      loading,
      plans,
      toggleExpand,
      handleToggleEnabled,
      formatDateTime,
      startEdit,
      confirmDeletePlan,
      expandedPlanId,
      editForm,
      cancelEdit,
      handleEdit,
      updating,
      editingPlanId,
      loadingResults,
      results,
      toggleResultDetail,
      expandedResultIds,
      showDeleteConfirm,
      handleDelete,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.scheduledTests.title'),
          width: 'wide',
          onClose: () => {
            $.emit('close')
          },
        })}
      >
        {
          <div className="components-admin-account-scheduled-tests-panel__panel">
            {
              <div className="components-admin-account-scheduled-tests-panel__panel-2">
                {
                  <p className="components-admin-account-scheduled-tests-panel__description">
                    {ui.text($.t('admin.scheduledTests.title'))}
                  </p>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      onClick: () => {
                        $.showAddForm = !$.showAddForm
                      },
                      className: 'components-admin-account-scheduled-tests-panel__action btn btn-primary',
                    })}
                  >
                    {<Icon {...ui.props({ name: 'plus', size: 'sm', strokeWidth: 2 })} />}{' '}
                    {ui.text($.t('admin.scheduledTests.addPlan'))}
                  </LiquidButton>
                }
              </div>
            }
            {$.showAddForm ? (
              <div className="components-admin-account-scheduled-tests-panel__panel-3">
                {
                  <div className="components-admin-account-scheduled-tests-panel__panel-4">
                    {ui.text($.t('admin.scheduledTests.addPlan'))}
                  </div>
                }
                {
                  <div className="components-admin-account-scheduled-tests-panel__panel-5">
                    {
                      <div>
                        {
                          <label className="components-admin-account-scheduled-tests-panel__label">
                            {ui.text($.t('admin.scheduledTests.model'))}
                          </label>
                        }
                        {
                          <Select
                            {...ui.props({
                              options: ctx.props.modelOptions,
                              placeholder: $.t('admin.scheduledTests.model'),
                              searchable: ctx.props.modelOptions.length > 5,
                              modelValue: $.newPlan.model_id,
                              onUpdateModelValue: ($next: any) => {
                                $.newPlan.model_id = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div>
                        {
                          <label className="components-admin-account-scheduled-tests-panel__label-2">
                            {ui.text($.t('admin.scheduledTests.cronExpression'))}{' '}
                            {
                              <HelpTooltip
                                {...ui.props({
                                  slots: {
                                    trigger: () => (
                                      <span className="components-admin-account-scheduled-tests-panel__text">
                                        {' ? '}
                                      </span>
                                    ),
                                  },
                                })}
                              >
                                {
                                  <div className="components-admin-account-scheduled-tests-panel__panel-6">
                                    {
                                      <p className="components-admin-account-scheduled-tests-panel__description-2">
                                        {ui.text($.t('admin.scheduledTests.cronTooltipTitle'))}
                                      </p>
                                    }
                                    {<p>{ui.text($.t('admin.scheduledTests.cronTooltipMeaning'))}</p>}
                                    {
                                      <p>
                                        {ui.text($.t('admin.scheduledTests.cronTooltipExampleEvery30Min'))}
                                      </p>
                                    }
                                    {<p>{ui.text($.t('admin.scheduledTests.cronTooltipExampleHourly'))}</p>}
                                    {<p>{ui.text($.t('admin.scheduledTests.cronTooltipExampleDaily'))}</p>}
                                    {<p>{ui.text($.t('admin.scheduledTests.cronTooltipExampleWeekly'))}</p>}
                                    {<p>{ui.text($.t('admin.scheduledTests.cronTooltipRange'))}</p>}
                                  </div>
                                }
                              </HelpTooltip>
                            }
                          </label>
                        }
                        {
                          <Input
                            {...ui.props({
                              placeholder: '*/30 * * * *',
                              hint: $.t('admin.scheduledTests.cronHelp'),
                              modelValue: $.newPlan.cron_expression,
                              onUpdateModelValue: ($next: any) => {
                                $.newPlan.cron_expression = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div>
                        {
                          <label className="components-admin-account-scheduled-tests-panel__label-2">
                            {ui.text($.t('admin.scheduledTests.maxResults'))}{' '}
                            {
                              <HelpTooltip
                                {...ui.props({
                                  slots: {
                                    trigger: () => (
                                      <span className="components-admin-account-scheduled-tests-panel__text">
                                        {' ? '}
                                      </span>
                                    ),
                                  },
                                })}
                              >
                                {
                                  <div className="components-admin-account-scheduled-tests-panel__panel-6">
                                    {
                                      <p className="components-admin-account-scheduled-tests-panel__description-2">
                                        {ui.text($.t('admin.scheduledTests.maxResultsTooltipTitle'))}
                                      </p>
                                    }
                                    {<p>{ui.text($.t('admin.scheduledTests.maxResultsTooltipMeaning'))}</p>}
                                    {<p>{ui.text($.t('admin.scheduledTests.maxResultsTooltipBody'))}</p>}
                                    {<p>{ui.text($.t('admin.scheduledTests.maxResultsTooltipExample'))}</p>}
                                    {<p>{ui.text($.t('admin.scheduledTests.maxResultsTooltipRange'))}</p>}
                                  </div>
                                }
                              </HelpTooltip>
                            }
                          </label>
                        }
                        {
                          <Input
                            {...ui.props({
                              type: 'number',
                              placeholder: '100',
                              modelValue: $.newPlan.max_results,
                              onUpdateModelValue: ($next: any) => {
                                $.newPlan.max_results = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div className="components-admin-account-scheduled-tests-panel__panel-7">
                        {
                          <label className="components-admin-account-scheduled-tests-panel__label-3">
                            {
                              <Toggle
                                {...ui.props({
                                  modelValue: $.newPlan.enabled,
                                  onUpdateModelValue: ($next: any) => {
                                    $.newPlan.enabled = $next
                                  },
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.scheduledTests.enabled'))}
                          </label>
                        }
                      </div>
                    }
                    {
                      <div className="components-admin-account-scheduled-tests-panel__panel-7">
                        {
                          <div>
                            {
                              <label className="components-admin-account-scheduled-tests-panel__label-3">
                                {
                                  <Toggle
                                    {...ui.props({
                                      modelValue: $.newPlan.auto_recover,
                                      onUpdateModelValue: ($next: any) => {
                                        $.newPlan.auto_recover = $next
                                      },
                                    })}
                                  />
                                }{' '}
                                {ui.text($.t('admin.scheduledTests.autoRecover'))}
                              </label>
                            }
                            {
                              <p className="components-admin-account-scheduled-tests-panel__description-3">
                                {ui.text($.t('admin.scheduledTests.autoRecoverHelp'))}
                              </p>
                            }
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div className="components-admin-account-scheduled-tests-panel__panel-8">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          onClick: () => {
                            $.showAddForm = false
                            $.resetNewPlan()
                          },
                          className: 'components-admin-account-scheduled-tests-panel__action-2',
                        })}
                      >
                        {ui.text($.t('common.cancel'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          onClick: $.handleCreate,
                          disabled: !$.newPlan.model_id || !$.newPlan.cron_expression || $.creating,
                          className: 'components-admin-account-scheduled-tests-panel__action-3',
                        })}
                      >
                        {$.creating ? (
                          <Icon
                            {...ui.props({
                              name: 'refresh',
                              size: 'sm',
                              className: 'components-admin-account-scheduled-tests-panel__icon',
                              strokeWidth: 2,
                            })}
                          />
                        ) : null}{' '}
                        {ui.text($.t('common.save'))}
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.loading ? (
              <div className="components-admin-account-scheduled-tests-panel__panel-9">
                {
                  <Icon
                    {...ui.props({
                      name: 'refresh',
                      size: 'md',
                      className: 'components-admin-account-scheduled-tests-panel__icon-2',
                      strokeWidth: 2,
                    })}
                  />
                }
                {
                  <span className="components-admin-account-scheduled-tests-panel__text-2">
                    {ui.text($.t('common.loading'))}
                    {'...'}
                  </span>
                }
              </div>
            ) : $.plans.length === 0 ? (
              <div className="components-admin-account-scheduled-tests-panel__panel-10">
                {
                  <Icon
                    {...ui.props({
                      name: 'calendar',
                      size: 'lg',
                      className: 'components-admin-account-scheduled-tests-panel__icon-3',
                      strokeWidth: 1.5,
                    })}
                  />
                }
                {
                  <p className="components-admin-account-scheduled-tests-panel__description">
                    {ui.text($.t('admin.scheduledTests.noPlans'))}
                  </p>
                }
              </div>
            ) : (
              <div className="components-admin-account-scheduled-tests-panel__panel-11">
                {ui.list($.plans, (plan) => (
                  <div key={plan.id} className="components-admin-account-scheduled-tests-panel__panel-12">
                    {
                      <div
                        {...ui.dom({
                          className: 'components-admin-account-scheduled-tests-panel__panel-13',
                          onClick: () => {
                            $.toggleExpand(plan.id)
                          },
                        })}
                      >
                        {
                          <div className="components-admin-account-scheduled-tests-panel__panel-14">
                            {
                              <div className="components-admin-account-scheduled-tests-panel__panel-15">
                                {
                                  <div className="components-admin-account-scheduled-tests-panel__panel-16">
                                    {ui.text(plan.model_id)}
                                  </div>
                                }
                                {
                                  <div className="components-admin-account-scheduled-tests-panel__panel-17">
                                    {ui.text(plan.cron_expression)}
                                  </div>
                                }
                              </div>
                            }
                            {
                              <div
                                {...ui.dom({
                                  className: 'components-admin-account-scheduled-tests-panel__panel-18',
                                  onClick: ui.event(['stop'], () => {}),
                                })}
                              >
                                {
                                  <Toggle
                                    {...ui.props({
                                      modelValue: plan.enabled,
                                      onUpdateModelValue: (val: boolean) => $.handleToggleEnabled(plan, val),
                                    })}
                                  />
                                }
                                {
                                  <span className="components-admin-account-scheduled-tests-panel__text-3">
                                    {ui.text(plan.enabled ? $.t('admin.scheduledTests.enabled') : '')}
                                  </span>
                                }
                              </div>
                            }
                            {plan.auto_recover ? (
                              <span className="components-admin-account-scheduled-tests-panel__text-4">
                                {ui.text($.t('admin.scheduledTests.autoRecover'))}
                              </span>
                            ) : null}
                          </div>
                        }
                        {
                          <div className="components-admin-account-scheduled-tests-panel__panel-19">
                            {plan.last_run_at ? (
                              <div className="components-admin-account-scheduled-tests-panel__panel-20">
                                {<div>{ui.text($.t('admin.scheduledTests.lastRun'))}</div>}
                                {<div>{ui.text($.formatDateTime(plan.last_run_at))}</div>}
                              </div>
                            ) : null}
                            {plan.next_run_at ? (
                              <div className="components-admin-account-scheduled-tests-panel__panel-20">
                                {<div>{ui.text($.t('admin.scheduledTests.nextRun'))}</div>}
                                {<div>{ui.text($.formatDateTime(plan.next_run_at))}</div>}
                              </div>
                            ) : null}
                            {
                              <div
                                {...ui.dom({
                                  className: 'components-admin-account-scheduled-tests-panel__panel-21',
                                  onClick: ui.event(['stop'], () => {}),
                                })}
                              >
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      onClick: () => {
                                        $.startEdit(plan)
                                      },
                                      className: 'components-admin-account-scheduled-tests-panel__action-4',
                                      title: $.t('admin.scheduledTests.editPlan'),
                                    })}
                                  >
                                    {<Icon {...ui.props({ name: 'edit', size: 'sm', strokeWidth: 2 })} />}
                                  </LiquidButton>
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      onClick: () => {
                                        $.confirmDeletePlan(plan)
                                      },
                                      className: 'components-admin-account-scheduled-tests-panel__action-5',
                                      title: $.t('admin.scheduledTests.deletePlan'),
                                    })}
                                  >
                                    {<Icon {...ui.props({ name: 'trash', size: 'sm', strokeWidth: 2 })} />}
                                  </LiquidButton>
                                }
                              </div>
                            }
                            {
                              <Icon
                                {...ui.props({
                                  name: 'chevronDown',
                                  size: 'sm',
                                  className: [
                                    'components-admin-account-scheduled-tests-panel__icon-4',
                                    $.expandedPlanId === plan.id
                                      ? 'components-admin-account-scheduled-tests-panel__icon-5'
                                      : '',
                                  ],
                                })}
                              />
                            }
                          </div>
                        }
                      </div>
                    }
                    {$.editingPlanId === plan.id ? (
                      <div
                        {...ui.dom({
                          className: 'components-admin-account-scheduled-tests-panel__panel-22',
                          onClick: ui.event(['stop'], () => {}),
                        })}
                      >
                        {
                          <div className="components-admin-account-scheduled-tests-panel__panel-23">
                            {ui.text($.t('admin.scheduledTests.editPlan'))}
                          </div>
                        }
                        {
                          <div className="components-admin-account-scheduled-tests-panel__panel-5">
                            {
                              <div>
                                {
                                  <label className="components-admin-account-scheduled-tests-panel__label">
                                    {ui.text($.t('admin.scheduledTests.model'))}
                                  </label>
                                }
                                {
                                  <Select
                                    {...ui.props({
                                      options: ctx.props.modelOptions,
                                      placeholder: $.t('admin.scheduledTests.model'),
                                      searchable: ctx.props.modelOptions.length > 5,
                                      modelValue: $.editForm.model_id,
                                      onUpdateModelValue: ($next: any) => {
                                        $.editForm.model_id = $next
                                      },
                                    })}
                                  />
                                }
                              </div>
                            }
                            {
                              <div>
                                {
                                  <label className="components-admin-account-scheduled-tests-panel__label-2">
                                    {ui.text($.t('admin.scheduledTests.cronExpression'))}{' '}
                                    {
                                      <HelpTooltip
                                        {...ui.props({
                                          slots: {
                                            trigger: () => (
                                              <span className="components-admin-account-scheduled-tests-panel__text">
                                                {' ? '}
                                              </span>
                                            ),
                                          },
                                        })}
                                      >
                                        {
                                          <div className="components-admin-account-scheduled-tests-panel__panel-6">
                                            {
                                              <p className="components-admin-account-scheduled-tests-panel__description-2">
                                                {ui.text($.t('admin.scheduledTests.cronTooltipTitle'))}
                                              </p>
                                            }
                                            {<p>{ui.text($.t('admin.scheduledTests.cronTooltipMeaning'))}</p>}
                                            {
                                              <p>
                                                {ui.text(
                                                  $.t('admin.scheduledTests.cronTooltipExampleEvery30Min'),
                                                )}
                                              </p>
                                            }
                                            {
                                              <p>
                                                {ui.text(
                                                  $.t('admin.scheduledTests.cronTooltipExampleHourly'),
                                                )}
                                              </p>
                                            }
                                            {
                                              <p>
                                                {ui.text($.t('admin.scheduledTests.cronTooltipExampleDaily'))}
                                              </p>
                                            }
                                            {
                                              <p>
                                                {ui.text(
                                                  $.t('admin.scheduledTests.cronTooltipExampleWeekly'),
                                                )}
                                              </p>
                                            }
                                            {<p>{ui.text($.t('admin.scheduledTests.cronTooltipRange'))}</p>}
                                          </div>
                                        }
                                      </HelpTooltip>
                                    }
                                  </label>
                                }
                                {
                                  <Input
                                    {...ui.props({
                                      placeholder: '*/30 * * * *',
                                      hint: $.t('admin.scheduledTests.cronHelp'),
                                      modelValue: $.editForm.cron_expression,
                                      onUpdateModelValue: ($next: any) => {
                                        $.editForm.cron_expression = $next
                                      },
                                    })}
                                  />
                                }
                              </div>
                            }
                            {
                              <div>
                                {
                                  <label className="components-admin-account-scheduled-tests-panel__label-2">
                                    {ui.text($.t('admin.scheduledTests.maxResults'))}{' '}
                                    {
                                      <HelpTooltip
                                        {...ui.props({
                                          slots: {
                                            trigger: () => (
                                              <span className="components-admin-account-scheduled-tests-panel__text">
                                                {' ? '}
                                              </span>
                                            ),
                                          },
                                        })}
                                      >
                                        {
                                          <div className="components-admin-account-scheduled-tests-panel__panel-6">
                                            {
                                              <p className="components-admin-account-scheduled-tests-panel__description-2">
                                                {ui.text($.t('admin.scheduledTests.maxResultsTooltipTitle'))}
                                              </p>
                                            }
                                            {
                                              <p>
                                                {ui.text(
                                                  $.t('admin.scheduledTests.maxResultsTooltipMeaning'),
                                                )}
                                              </p>
                                            }
                                            {
                                              <p>
                                                {ui.text($.t('admin.scheduledTests.maxResultsTooltipBody'))}
                                              </p>
                                            }
                                            {
                                              <p>
                                                {ui.text(
                                                  $.t('admin.scheduledTests.maxResultsTooltipExample'),
                                                )}
                                              </p>
                                            }
                                            {
                                              <p>
                                                {ui.text($.t('admin.scheduledTests.maxResultsTooltipRange'))}
                                              </p>
                                            }
                                          </div>
                                        }
                                      </HelpTooltip>
                                    }
                                  </label>
                                }
                                {
                                  <Input
                                    {...ui.props({
                                      type: 'number',
                                      placeholder: '100',
                                      modelValue: $.editForm.max_results,
                                      onUpdateModelValue: ($next: any) => {
                                        $.editForm.max_results = $next
                                      },
                                    })}
                                  />
                                }
                              </div>
                            }
                            {
                              <div className="components-admin-account-scheduled-tests-panel__panel-7">
                                {
                                  <label className="components-admin-account-scheduled-tests-panel__label-3">
                                    {
                                      <Toggle
                                        {...ui.props({
                                          modelValue: $.editForm.enabled,
                                          onUpdateModelValue: ($next: any) => {
                                            $.editForm.enabled = $next
                                          },
                                        })}
                                      />
                                    }{' '}
                                    {ui.text($.t('admin.scheduledTests.enabled'))}
                                  </label>
                                }
                              </div>
                            }
                            {
                              <div className="components-admin-account-scheduled-tests-panel__panel-7">
                                {
                                  <div>
                                    {
                                      <label className="components-admin-account-scheduled-tests-panel__label-3">
                                        {
                                          <Toggle
                                            {...ui.props({
                                              modelValue: $.editForm.auto_recover,
                                              onUpdateModelValue: ($next: any) => {
                                                $.editForm.auto_recover = $next
                                              },
                                            })}
                                          />
                                        }{' '}
                                        {ui.text($.t('admin.scheduledTests.autoRecover'))}
                                      </label>
                                    }
                                    {
                                      <p className="components-admin-account-scheduled-tests-panel__description-3">
                                        {ui.text($.t('admin.scheduledTests.autoRecoverHelp'))}
                                      </p>
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        }
                        {
                          <div className="components-admin-account-scheduled-tests-panel__panel-8">
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  onClick: $.cancelEdit,
                                  className: 'components-admin-account-scheduled-tests-panel__action-2',
                                })}
                              >
                                {ui.text($.t('common.cancel'))}
                              </LiquidButton>
                            }
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  onClick: $.handleEdit,
                                  disabled: !$.editForm.model_id || !$.editForm.cron_expression || $.updating,
                                  className: 'components-admin-account-scheduled-tests-panel__action-3',
                                })}
                              >
                                {$.updating ? (
                                  <Icon
                                    {...ui.props({
                                      name: 'refresh',
                                      size: 'sm',
                                      className: 'components-admin-account-scheduled-tests-panel__icon',
                                      strokeWidth: 2,
                                    })}
                                  />
                                ) : null}{' '}
                                {ui.text($.t('common.save'))}
                              </LiquidButton>
                            }
                          </div>
                        }
                      </div>
                    ) : null}
                    {$.expandedPlanId === plan.id ? (
                      <div className="components-admin-account-scheduled-tests-panel__panel-24">
                        {
                          <div className="components-admin-account-scheduled-tests-panel__panel-23">
                            {ui.text($.t('admin.scheduledTests.results'))}
                          </div>
                        }
                        {$.loadingResults ? (
                          <div className="components-admin-account-scheduled-tests-panel__panel-25">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'refresh',
                                  size: 'sm',
                                  className: 'components-admin-account-scheduled-tests-panel__icon-2',
                                  strokeWidth: 2,
                                })}
                              />
                            }
                            {
                              <span className="components-admin-account-scheduled-tests-panel__text-5">
                                {ui.text($.t('common.loading'))}
                                {'...'}
                              </span>
                            }
                          </div>
                        ) : $.results.length === 0 ? (
                          <div className="components-admin-account-scheduled-tests-panel__panel-26">
                            {ui.text($.t('admin.scheduledTests.noResults'))}
                          </div>
                        ) : (
                          <div className="components-admin-account-scheduled-tests-panel__panel-27">
                            {ui.list($.results, (result) => (
                              <div
                                key={result.id}
                                className="components-admin-account-scheduled-tests-panel__panel-28"
                              >
                                {
                                  <div className="components-admin-account-scheduled-tests-panel__panel-2">
                                    {
                                      <div className="components-admin-account-scheduled-tests-panel__panel-29">
                                        {
                                          <span
                                            {...ui.dom({
                                              className: [
                                                'components-admin-account-scheduled-tests-panel__text-7',
                                                result.status === 'success'
                                                  ? 'components-admin-account-scheduled-tests-panel__text-8'
                                                  : result.status === 'running'
                                                    ? 'components-admin-account-scheduled-tests-panel__text-9'
                                                    : 'components-admin-account-scheduled-tests-panel__text-10',
                                              ],
                                            })}
                                          >
                                            {ui.text(
                                              result.status === 'success'
                                                ? $.t('admin.scheduledTests.success')
                                                : result.status === 'running'
                                                  ? $.t('admin.scheduledTests.running')
                                                  : $.t('admin.scheduledTests.failed'),
                                            )}
                                          </span>
                                        }
                                        {result.latency_ms > 0 ? (
                                          <span className="components-admin-account-scheduled-tests-panel__text-3">
                                            {ui.text(result.latency_ms)}
                                            {'ms '}
                                          </span>
                                        ) : null}
                                      </div>
                                    }
                                    {
                                      <span className="components-admin-account-scheduled-tests-panel__text-6">
                                        {ui.text($.formatDateTime(result.started_at))}
                                      </span>
                                    }
                                  </div>
                                }
                                {result.error_message ? (
                                  <div className="components-admin-account-scheduled-tests-panel__panel-30">
                                    {
                                      <div
                                        {...ui.dom({
                                          className:
                                            'components-admin-account-scheduled-tests-panel__panel-31',
                                          onClick: () => {
                                            $.toggleResultDetail(result.id)
                                          },
                                        })}
                                      >
                                        {ui.text($.t('admin.scheduledTests.errorMessage'))}{' '}
                                        {
                                          <Icon
                                            {...ui.props({
                                              name: 'chevronDown',
                                              size: 'sm',
                                              className: [
                                                'components-admin-account-scheduled-tests-panel__icon-6',
                                                $.expandedResultIds.has(result.id)
                                                  ? 'components-admin-account-scheduled-tests-panel__icon-5'
                                                  : '',
                                              ],
                                            })}
                                          />
                                        }
                                      </div>
                                    }
                                    {$.expandedResultIds.has(result.id) ? (
                                      <pre className="components-admin-account-scheduled-tests-panel__pre">
                                        {ui.text(result.error_message)}
                                      </pre>
                                    ) : null}
                                  </div>
                                ) : result.response_text ? (
                                  <div className="components-admin-account-scheduled-tests-panel__panel-30">
                                    {
                                      <div
                                        {...ui.dom({
                                          className:
                                            'components-admin-account-scheduled-tests-panel__panel-32',
                                          onClick: () => {
                                            $.toggleResultDetail(result.id)
                                          },
                                        })}
                                      >
                                        {ui.text($.t('admin.scheduledTests.responseText'))}{' '}
                                        {
                                          <Icon
                                            {...ui.props({
                                              name: 'chevronDown',
                                              size: 'sm',
                                              className: [
                                                'components-admin-account-scheduled-tests-panel__icon-6',
                                                $.expandedResultIds.has(result.id)
                                                  ? 'components-admin-account-scheduled-tests-panel__icon-5'
                                                  : '',
                                              ],
                                            })}
                                          />
                                        }
                                      </div>
                                    }
                                    {$.expandedResultIds.has(result.id) ? (
                                      <pre className="components-admin-account-scheduled-tests-panel__pre-2">
                                        {ui.text(result.response_text)}
                                      </pre>
                                    ) : null}
                                  </div>
                                ) : null}
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    ) : null}
                  </div>
                ))}
              </div>
            )}
          </div>
        }
        {
          <ConfirmDialog
            {...ui.props({
              show: $.showDeleteConfirm,
              title: $.t('admin.scheduledTests.deletePlan'),
              message: $.t('admin.scheduledTests.confirmDelete'),
              confirmText: $.t('common.delete'),
              cancelText: $.t('common.cancel'),
              danger: true,
              onConfirm: $.handleDelete,
              onCancel: () => {
                $.showDeleteConfirm = false
              },
            })}
          />
        }
      </BaseDialog>
    )
  },
)
