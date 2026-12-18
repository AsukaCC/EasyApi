import { LiquidButton } from '@/components/liquid'
import { computed, reactive, ref, shallowRef, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type {
  SubscriptionBulkAction,
  SubscriptionBulkActionRequest,
  SubscriptionBulkActionResult,
} from '@/api/admin/subscriptions'
import BaseDialog from '@/components/common/BaseDialog'
import type { UserSubscription } from '@/types'
import {
  completeBulkSubscriptionOperation,
  prepareBulkSubscriptionOperation,
  type BulkSubscriptionOperation,
} from './bulkSubscriptionOperation'

import * as ui from '@/ui/view'

export default ui.view(
  'BulkSubscriptionActionDialog',
  ['show', 'action', 'subscriptions'],
  ['onClose', 'onCompleted'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      action: SubscriptionBulkAction
      subscriptions: UserSubscription[]
    }>()

    const emit = ctx.events<{
      close: []
      completed: [result: SubscriptionBulkActionResult]
    }>()

    const { t } = useI18n()
    const quotaWindows = ['daily', 'weekly', 'monthly'] as const
    const days = ref<number | string>(30)
    const windows = reactive({ daily: true, weekly: true, monthly: true })
    const submitting = ref(false)
    const requestError = ref('')
    const result = shallowRef<SubscriptionBulkActionResult | null>(null)
    const pendingOperation = shallowRef<BulkSubscriptionOperation | null>(null)
    const targets = ref<{ id: string; email?: string; group?: string; groupId: string }[]>([])
    const submittedAction = ref<SubscriptionBulkAction | null>(null)

    const currentAction = computed(() => submittedAction.value ?? props.action)
    const parametersLocked = computed(() => submitting.value || !!pendingOperation.value || !!result.value)
    const canClose = computed(() => !submitting.value)
    const failedResults = computed(() => result.value?.results.filter((item) => !item.success) ?? [])
    const validationError = computed(() => {
      if (targets.value.length === 0) return t('admin.subscriptions.bulk.selectionRequired')
      if (targets.value.length > 100) return t('admin.subscriptions.bulk.selectionLimit')
      if (currentAction.value === 'extend') {
        const value = Number(days.value)
        if (!Number.isInteger(value) || value === 0 || Math.abs(value) > 36500) {
          return t('admin.subscriptions.bulk.invalidDays')
        }
      }
      if (currentAction.value === 'reset_quota' && !quotaWindows.some((window) => windows[window])) {
        return t('admin.subscriptions.bulk.selectWindow')
      }
      return ''
    })

    watch(
      () => props.subscriptions,
      (subscriptions) => {
        if (parametersLocked.value) return
        targets.value = subscriptions.map((subscription) => ({
          id: subscription.id,
          email: subscription.user?.email,
          group: subscription.group?.name,
          groupId: subscription.group_id,
        }))
      },
      { immediate: true },
    )

    function handleClose() {
      if (canClose.value) emit('close')
    }

    function failedTargetLabel(id: string) {
      const target = targets.value.find((item) => item.id === id)
      return target?.email ? target.email + ' · #' + id : '#' + id
    }

    async function submit() {
      if (submitting.value || result.value) return
      if (!pendingOperation.value) {
        if (validationError.value) return
        const request: SubscriptionBulkActionRequest = {
          subscription_ids: targets.value.map((subscription) => subscription.id),
          action: props.action,
        }
        if (request.action === 'extend') request.days = Number(days.value)
        if (request.action === 'reset_quota') Object.assign(request, { ...windows })
        pendingOperation.value = prepareBulkSubscriptionOperation(request)
        submittedAction.value = request.action
      }

      const operation = pendingOperation.value
      submitting.value = true
      requestError.value = ''
      try {
        result.value = await adminAPI.subscriptions.bulkAction(operation.request, operation.key)
        completeBulkSubscriptionOperation(operation)
        pendingOperation.value = null
        emit('completed', result.value)
      } catch (error: unknown) {
        const failure = error as {
          status?: number
          message?: string
          response?: { status?: number; data?: { message?: string } }
        }
        requestError.value =
          failure?.message || failure?.response?.data?.message || t('admin.subscriptions.bulk.requestFailed')
        const status = failure?.status ?? failure?.response?.status
        if (
          !operation.outcomeUncertain &&
          status &&
          status >= 400 &&
          status < 500 &&
          status !== 408 &&
          status !== 409
        ) {
          completeBulkSubscriptionOperation(operation)
          pendingOperation.value = null
          submittedAction.value = null
        } else {
          operation.outcomeUncertain = true
        }
      } finally {
        submitting.value = false
      }
    }

    const $ = ui.bindings({
      t,
      currentAction,
      canClose,
      handleClose,
      result,
      submitting,
      pendingOperation,
      validationError,
      submit,
      targets,
      parametersLocked,
      days,
      quotaWindows,
      windows,
      requestError,
      failedResults,
      failedTargetLabel,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.subscriptions.bulk.' + $.currentAction),
          width: 'normal',
          closeOnEscape: $.canClose,
          showCloseButton: $.canClose,
          onClose: $.handleClose,
          slots: {
            footer: () => (
              <div className="flex justify-end gap-3">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      disabled: !$.canClose,
                      onClick: $.handleClose,
                    })}
                  >
                    {ui.text($.result ? $.t('common.close') : $.t('common.cancel'))}
                  </LiquidButton>
                }
                {!$.result ? (
                  <button
                    {...ui.dom({
                      type: 'submit',
                      form: 'bulk-subscription-action-form',
                      className: ['btn', $.currentAction === 'revoke' ? 'btn-danger' : 'btn-primary'],
                      disabled: $.submitting || (!$.pendingOperation && !!$.validationError),
                    })}
                  >
                    {ui.text(
                      $.submitting
                        ? $.t('common.processing')
                        : $.pendingOperation
                          ? $.t('admin.subscriptions.bulk.retry')
                          : $.t('admin.subscriptions.bulk.confirm'),
                    )}
                  </button>
                ) : null}
              </div>
            ),
          },
        })}
      >
        {
          <form
            {...ui.dom({
              id: 'bulk-subscription-action-form',
              className: 'space-y-4',
              noValidate: true,
              onSubmit: ui.event(['prevent'], $.submit),
            })}
          >
            {
              <div>
                {
                  <p className="mb-2 text-sm font-medium text-gray-900 dark:text-gray-100">
                    {ui.text(
                      $.t('admin.subscriptions.bulk.confirmTargets', {
                        count: $.targets.length,
                      }),
                    )}
                  </p>
                }
                {
                  <ul className="max-h-48 divide-y divide-gray-100 overflow-y-auto rounded-lg border border-gray-200 dark:divide-dark-700 dark:border-dark-600">
                    {ui.list($.targets, (subscription) => (
                      <li key={subscription.id} className="px-3 py-2 text-sm">
                        {
                          <div className="break-all text-gray-900 dark:text-gray-100">
                            {ui.text(subscription.email || '#' + subscription.id)}
                          </div>
                        }
                        {
                          <div className="break-words text-xs text-gray-500 dark:text-gray-400">
                            {ui.text(
                              subscription.group ||
                                $.t('admin.subscriptions.bulk.groupFallback', {
                                  id: subscription.groupId,
                                }),
                            )}{' '}
                            {subscription.email ? (
                              <span className="ml-2">
                                {'#'}
                                {ui.text(subscription.id)}
                              </span>
                            ) : null}
                          </div>
                        }
                      </li>
                    ))}
                  </ul>
                }
              </div>
            }
            {
              <fieldset
                {...ui.dom({ disabled: $.parametersLocked, className: 'space-y-3 disabled:opacity-70' })}
              >
                {$.currentAction === 'extend' ? (
                  <div>
                    {
                      <label htmlFor="bulk-subscription-days" className="input-label">
                        {ui.text($.t('admin.subscriptions.form.adjustDays'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            id: 'bulk-subscription-days',
                            type: 'number',
                            min: '-36500',
                            max: '36500',
                            step: '1',
                            className: 'input',
                            placeholder: $.t('admin.subscriptions.adjustDaysPlaceholder'),
                          },
                          ui.control(
                            'input',
                            'number',
                            $.days,
                            ($next: any) => {
                              $.days = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <p className="mt-1 text-xs text-gray-500 dark:text-gray-400">
                        {ui.text($.t('admin.subscriptions.bulk.extendHint'))}
                      </p>
                    }
                  </div>
                ) : $.currentAction === 'reset_quota' ? (
                  <>
                    {
                      <legend className="text-sm font-medium text-gray-700 dark:text-gray-200">
                        {ui.text($.t('admin.subscriptions.bulk.resetWindows'))}
                      </legend>
                    }
                    {
                      <div className="flex flex-wrap gap-5">
                        {ui.list($.quotaWindows, (window) => (
                          <label
                            key={window}
                            className="flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300"
                          >
                            {
                              <input
                                {...ui.dom(
                                  {
                                    name: window,
                                    type: 'checkbox',
                                    className:
                                      'h-4 w-4 rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                                  },
                                  ui.control(
                                    'input',
                                    'checkbox',
                                    $.windows[window],
                                    ($next: any) => {
                                      $.windows[window] = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }{' '}
                            {ui.text($.t('admin.subscriptions.' + window))}
                          </label>
                        ))}
                      </div>
                    }
                    {
                      <p className="text-xs text-gray-500 dark:text-gray-400">
                        {ui.text($.t('admin.subscriptions.bulk.resetHint'))}
                      </p>
                    }
                  </>
                ) : (
                  <p className="rounded-lg bg-amber-50 p-3 text-sm text-amber-800 dark:bg-amber-900/20 dark:text-amber-200">
                    {ui.text($.t('admin.subscriptions.bulk.' + $.currentAction + 'Hint'))}
                  </p>
                )}
              </fieldset>
            }
            {$.validationError && !$.parametersLocked ? (
              <p role="alert" className="text-sm text-red-600 dark:text-red-400">
                {ui.text($.validationError)}
              </p>
            ) : null}
            {$.requestError ? (
              <div
                role="alert"
                className="space-y-2 rounded-lg bg-red-50 p-3 text-sm text-red-700 dark:bg-red-900/20 dark:text-red-300"
              >
                {<p>{ui.text($.requestError)}</p>}
                {$.pendingOperation ? <p>{ui.text($.t('admin.subscriptions.bulk.retryHint'))}</p> : null}
              </div>
            ) : null}
            {$.result ? (
              <div aria-live="polite" className="space-y-3">
                {
                  <p className="rounded-lg bg-gray-50 p-3 text-sm font-medium text-gray-900 dark:bg-dark-700 dark:text-gray-100">
                    {ui.text(
                      $.t('admin.subscriptions.bulk.result', {
                        success: $.result.success_count,
                        failed: $.result.failed_count,
                      }),
                    )}
                  </p>
                }
                {$.failedResults.length ? (
                  <ul className="max-h-48 space-y-2 overflow-y-auto">
                    {ui.list($.failedResults, (item) => (
                      <li
                        key={item.subscription_id}
                        className="rounded-lg bg-red-50 p-3 text-sm text-red-700 dark:bg-red-900/20 dark:text-red-300"
                      >
                        {
                          <p className="break-all font-medium">
                            {ui.text($.failedTargetLabel(item.subscription_id))}
                          </p>
                        }
                        {
                          <p className="mt-1 break-words">
                            {ui.text(item.error || $.t('admin.subscriptions.bulk.itemFailed'))}
                          </p>
                        }
                      </li>
                    ))}
                  </ul>
                ) : null}
              </div>
            ) : null}
          </form>
        }
      </BaseDialog>
    )
  },
)
