import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { Account, TempUnschedulableStatus } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import { formatDateTime } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'TempUnschedStatusModal',
  ['show', 'account'],
  ['onClose', 'onReset'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      account: Account | null
    }>()

    const emit = ctx.events<{
      close: []
      reset: [account: Account]
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()

    const loading = ref(false)
    const resetting = ref(false)
    const status = ref<TempUnschedulableStatus | null>(null)
    let requestVersion = 0

    const state = computed(() => status.value?.state || null)

    const isActive = computed(() => {
      if (!status.value?.active || !state.value) return false
      return state.value.until_unix * 1000 > Date.now()
    })

    const ruleIndexDisplay = computed(() => {
      if (!state.value || !state.value.matched_keyword || state.value.rule_index < 0) return '-'
      return state.value.rule_index + 1
    })

    const hasThresholdEvidence = computed(() => (state.value?.trigger_count || 0) > 1)

    const triggerEvidenceText = computed(() => {
      const count = state.value?.trigger_count || 0
      const threshold = state.value?.trigger_threshold || 0
      const minutes = state.value?.trigger_window_minutes || 0
      if (threshold > 0 && minutes > 0) {
        return t('admin.accounts.tempUnschedulable.multipleErrorTrigger', { count, threshold, minutes })
      }
      if (threshold > 0) {
        return t('admin.accounts.tempUnschedulable.multipleErrorTriggerNoWindow', { count, threshold })
      }
      if (minutes > 0) {
        return t('admin.accounts.tempUnschedulable.multipleErrorCountInWindow', { count, minutes })
      }
      return t('admin.accounts.tempUnschedulable.multipleErrorCount', { count })
    })

    const triggeredAtText = computed(() => {
      if (!state.value?.triggered_at_unix) return '-'
      return formatDateTime(new Date(state.value.triggered_at_unix * 1000))
    })

    const untilText = computed(() => {
      if (!state.value?.until_unix) return '-'
      return formatDateTime(new Date(state.value.until_unix * 1000))
    })

    const remainingText = computed(() => {
      if (!state.value) return '-'
      const remainingMs = state.value.until_unix * 1000 - Date.now()
      if (remainingMs <= 0) {
        return t('admin.accounts.tempUnschedulable.expired')
      }
      const minutes = Math.ceil(remainingMs / 60000)
      if (minutes < 60) {
        return t('admin.accounts.tempUnschedulable.remainingMinutes', { minutes })
      }
      const hours = Math.floor(minutes / 60)
      const rest = minutes % 60
      if (rest === 0) {
        return t('admin.accounts.tempUnschedulable.remainingHours', { hours })
      }
      return t('admin.accounts.tempUnschedulable.remainingHoursMinutes', { hours, minutes: rest })
    })

    const loadStatus = async () => {
      if (!props.account) return
      const version = ++requestVersion
      status.value = null
      loading.value = true
      try {
        const result = await adminAPI.accounts.getTempUnschedulableStatus(props.account.id)
        if (version === requestVersion) status.value = result
      } catch (error: any) {
        if (version !== requestVersion) return
        appStore.showError(error?.message || t('admin.accounts.tempUnschedulable.failedToLoad'))
        status.value = null
      } finally {
        if (version === requestVersion) loading.value = false
      }
    }

    const handleClose = () => {
      emit('close')
    }

    const handleReset = async () => {
      if (!props.account) return
      resetting.value = true
      try {
        const updated = await adminAPI.accounts.recoverState(props.account.id)
        appStore.showSuccess(t('admin.accounts.recoverStateSuccess'))
        emit('reset', updated)
        handleClose()
      } catch (error: any) {
        appStore.showError(error?.message || t('admin.accounts.recoverStateFailed'))
      } finally {
        resetting.value = false
      }
    }

    watch(
      () => [props.show, props.account?.id],
      ([visible], _, onCleanup) => {
        onCleanup(() => {
          requestVersion++
        })
        if (visible && props.account) {
          loadStatus()
          return
        }
        status.value = null
      },
    )

    const $ = ui.bindings({
      t,
      handleClose,
      resetting,
      isActive,
      handleReset,
      loading,
      triggeredAtText,
      untilText,
      remainingText,
      state,
      ruleIndexDisplay,
      triggerEvidenceText,
      hasThresholdEvidence,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.accounts.tempUnschedulable.statusTitle'),
          width: 'normal',
          onClose: $.handleClose,
          slots: {
            footer: () => (
              <div className="components-account-temp-unsched-status-modal__panel-10">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      onClick: $.handleClose,
                    })}
                  >
                    {ui.text($.t('common.close'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'aria-busy': $.resetting,
                      type: 'button',
                      className: 'btn btn-primary',
                      disabled: !$.isActive || $.resetting,
                      onClick: $.handleReset,
                    })}
                  >
                    {$.resetting ? (
                      <LoadingSpinner {...ui.props({ size: 'sm', color: 'inherit', decorative: true })} />
                    ) : null}{' '}
                    {ui.text($.t('admin.accounts.recoverState'))}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {
          <div className="components-account-temp-unsched-status-modal__panel">
            {$.loading ? (
              <LoadingState
                {...ui.props({
                  variant: 'section',
                  size: 'sm',
                  className: 'components-account-temp-unsched-status-modal__panel-2',
                })}
              />
            ) : !$.isActive ? (
              <div className="components-account-temp-unsched-status-modal__panel-3">
                {ui.text($.t('admin.accounts.tempUnschedulable.notActive'))}
              </div>
            ) : (
              <div className="components-account-temp-unsched-status-modal__panel">
                {
                  <div className="components-account-temp-unsched-status-modal__panel-4">
                    {ui.text($.t('admin.accounts.recoverStateHint'))}
                  </div>
                }
                {
                  <div className="components-account-temp-unsched-status-modal__panel-5">
                    {
                      <p className="components-account-temp-unsched-status-modal__description">
                        {ui.text($.t('admin.accounts.tempUnschedulable.accountName'))}
                      </p>
                    }
                    {
                      <p className="components-account-temp-unsched-status-modal__description-2">
                        {ui.text(ctx.props.account?.name || '-')}
                      </p>
                    }
                  </div>
                }
                {
                  <div className="components-account-temp-unsched-status-modal__panel-6">
                    {
                      <div className="components-account-temp-unsched-status-modal__panel-7">
                        {
                          <p className="components-account-temp-unsched-status-modal__description">
                            {ui.text($.t('admin.accounts.tempUnschedulable.triggeredAt'))}
                          </p>
                        }
                        {
                          <p className="components-account-temp-unsched-status-modal__description-2">
                            {ui.text($.triggeredAtText)}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-temp-unsched-status-modal__panel-7">
                        {
                          <p className="components-account-temp-unsched-status-modal__description">
                            {ui.text($.t('admin.accounts.tempUnschedulable.until'))}
                          </p>
                        }
                        {
                          <p className="components-account-temp-unsched-status-modal__description-2">
                            {ui.text($.untilText)}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-temp-unsched-status-modal__panel-7">
                        {
                          <p className="components-account-temp-unsched-status-modal__description">
                            {ui.text($.t('admin.accounts.tempUnschedulable.remaining'))}
                          </p>
                        }
                        {
                          <p className="components-account-temp-unsched-status-modal__description-2">
                            {ui.text($.remainingText)}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-temp-unsched-status-modal__panel-7">
                        {
                          <p className="components-account-temp-unsched-status-modal__description">
                            {ui.text($.t('admin.accounts.tempUnschedulable.errorCode'))}
                          </p>
                        }
                        {
                          <p className="components-account-temp-unsched-status-modal__description-2">
                            {ui.text($.state?.status_code || '-')}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-temp-unsched-status-modal__panel-7">
                        {
                          <p className="components-account-temp-unsched-status-modal__description">
                            {ui.text($.t('admin.accounts.tempUnschedulable.matchedKeyword'))}
                          </p>
                        }
                        {
                          <p className="components-account-temp-unsched-status-modal__description-2">
                            {ui.text($.state?.matched_keyword || '-')}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-temp-unsched-status-modal__panel-7">
                        {
                          <p className="components-account-temp-unsched-status-modal__description">
                            {ui.text($.t('admin.accounts.tempUnschedulable.ruleOrder'))}
                          </p>
                        }
                        {
                          <p className="components-account-temp-unsched-status-modal__description-2">
                            {ui.text($.ruleIndexDisplay)}
                          </p>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div className="components-account-temp-unsched-status-modal__panel-7">
                    {
                      <p className="components-account-temp-unsched-status-modal__description">
                        {ui.text($.t('admin.accounts.tempUnschedulable.errorMessage'))}
                      </p>
                    }
                    {
                      <div className="components-account-temp-unsched-status-modal__panel-8">
                        {ui.text($.state?.error_message || '-')}
                      </div>
                    }
                  </div>
                }
                {$.hasThresholdEvidence ? (
                  <div
                    className="components-account-temp-unsched-status-modal__panel-9"
                    data-testid="temp-unsched-trigger-evidence"
                  >
                    {ui.text($.triggerEvidenceText)}
                  </div>
                ) : null}
              </div>
            )}
          </div>
        }
      </BaseDialog>
    )
  },
)
