import { LiquidButton } from '@/components/liquid'
import { extractApiErrorMessage } from '@/utils/apiError'
import { computed, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import { adminPaymentAPI } from '@/api/admin/payment'
import { rechargeBonusPointsForAmount } from '@/components/payment/rechargeBonus'
import type { RechargeBonusTier } from '@/types/payment'
import type { AdminUser } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import { formatPoints } from '@/utils/format'
import './UserBalanceModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'UserBalanceModal',
  ['show', 'user', 'operation'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{ show: boolean; user: AdminUser | null; operation: 'add' | 'subtract' }>()
    const emit = ctx.emit
    const { t } = useI18n()
    const appStore = useAppStore()

    const submitting = ref(false)
    const form = reactive({
      amount: 0,
      notes: '',
      balanceType: 'recharge' as 'recharge' | 'bonus',
      bonusValidityDays: 90,
    })
    const bonusTiers = ref<RechargeBonusTier[]>([])
    const tiersLoading = ref(false)
    const tiersFailed = ref(false)
    const isRecharge = computed(() => props.operation === 'add' && form.balanceType === 'recharge')
    const bonusPoints = computed(() =>
      isRecharge.value ? rechargeBonusPointsForAmount(bonusTiers.value, form.amount) : 0,
    )
    let tiersRequest = 0

    async function loadBonusTiers() {
      const request = ++tiersRequest
      tiersLoading.value = true
      tiersFailed.value = false
      bonusTiers.value = []
      try {
        const { data } = await adminPaymentAPI.getConfig()
        if (request === tiersRequest) bonusTiers.value = data.recharge_bonus_tiers ?? []
      } catch {
        if (request === tiersRequest) tiersFailed.value = true
      } finally {
        if (request === tiersRequest) tiersLoading.value = false
      }
    }

    watch(
      () => [props.show, props.operation, props.user?.id] as const,
      ([show]) => {
        ++tiersRequest
        if (show) {
          form.amount = 0
          form.notes = ''
          form.balanceType = 'recharge'
          form.bonusValidityDays = 90
          if (props.operation === 'add') void loadBonusTiers()
        }
      },
      { immediate: true },
    )

    // 填入全部余额
    const fillAllBalance = () => {
      if (props.user) {
        form.amount = props.user.available_balance ?? 0
      }
    }

    const calculateNewBalance = () => {
      if (!props.user) return 0
      const current = (props.user.available_balance ?? 0) - (props.user.overdraft_amount ?? 0)
      const result =
        props.operation === 'add' ? current + form.amount + bonusPoints.value : current - form.amount
      // 避免浮点数精度问题导致的 -0.00 显示
      return Math.abs(result) < 1e-10 ? 0 : result
    }
    const handleBalanceSubmit = async () => {
      if (!props.user || submitting.value || (isRecharge.value && (tiersLoading.value || tiersFailed.value)))
        return
      if (!Number.isFinite(form.amount) || form.amount <= 0) {
        appStore.showError(t('admin.users.amountRequired'))
        return
      }
      // 退款时验证金额不超过实际余额
      const available = props.user.available_balance ?? 0
      if (props.operation === 'subtract' && form.amount > Math.max(available, 0)) {
        appStore.showError(t('admin.users.insufficientBalance'))
        return
      }
      submitting.value = true
      try {
        await adminAPI.users.updateBalance(
          props.user.id,
          form.amount,
          props.operation,
          form.notes,
          form.balanceType,
          form.bonusValidityDays,
        )
        appStore.showSuccess(t('common.success'))
        emit('success')
        emit('close')
      } catch (e: any) {
        console.error('Failed to update balance:', e)
        appStore.showError(extractApiErrorMessage(e, t('common.error')))
      } finally {
        submitting.value = false
      }
    }

    const $ = ui.bindings({
      t,
      submitting,
      form,
      isRecharge,
      tiersLoading,
      tiersFailed,
      handleBalanceSubmit,
      formatPoints,
      fillAllBalance,
      loadBonusTiers,
      bonusPoints,
      calculateNewBalance,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-353545cb3': '',
          show: ctx.props.show,
          title: ctx.props.operation === 'add' ? $.t('admin.users.deposit') : $.t('admin.users.withdraw'),
          width: 'narrow',
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div data-s-353545cb3="" className="components-admin-user-user-balance-modal__panel-9">
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-353545cb3': '',
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('close')
                      },
                      className: 'btn btn-secondary',
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <button
                    {...ui.dom({
                      'data-s-353545cb3': '',
                      type: 'submit',
                      form: 'balance-form',
                      disabled:
                        $.submitting || !$.form.amount || ($.isRecharge && ($.tiersLoading || $.tiersFailed)),
                      className: [
                        'btn',
                        ctx.props.operation === 'add'
                          ? 'components-admin-user-user-balance-modal__action-2'
                          : 'btn-danger',
                      ],
                    })}
                  >
                    {ui.text($.submitting ? $.t('common.saving') : $.t('common.confirm'))}
                  </button>
                }
              </div>
            ),
          },
        })}
      >
        {ctx.props.user ? (
          <form
            {...ui.dom({
              'data-s-353545cb3': '',
              id: 'balance-form',
              onSubmit: ui.event(['prevent'], $.handleBalanceSubmit),
              className: 'components-admin-user-user-balance-modal__form',
            })}
          >
            {
              <div data-s-353545cb3="" className="components-admin-user-user-balance-modal__panel">
                {
                  <div data-s-353545cb3="" className="components-admin-user-user-balance-modal__panel-2">
                    {
                      <span data-s-353545cb3="" className="components-admin-user-user-balance-modal__text">
                        {ui.text(ctx.props.user.email.charAt(0).toUpperCase())}
                      </span>
                    }
                  </div>
                }
                {
                  <div data-s-353545cb3="" className="components-admin-user-user-balance-modal__panel-3">
                    {
                      <p
                        data-s-353545cb3=""
                        className="components-admin-user-user-balance-modal__description"
                      >
                        {ui.text(ctx.props.user.email)}
                      </p>
                    }
                    {
                      <p
                        data-s-353545cb3=""
                        className="components-admin-user-user-balance-modal__description-2"
                      >
                        {ui.text($.t('admin.users.currentBalance'))}
                        {': '}
                        {ui.text($.formatPoints(ctx.props.user.available_balance ?? 0))}
                      </p>
                    }
                  </div>
                }
              </div>
            }
            {
              <div data-s-353545cb3="">
                {
                  <label data-s-353545cb3="" htmlFor="balance-amount" className="input-label">
                    {ui.text(
                      ctx.props.operation === 'add'
                        ? $.t('admin.users.depositAmount')
                        : $.t('admin.users.withdrawAmount'),
                    )}
                    {' ('}
                    {ui.text($.t('common.points'))}
                    {')'}
                  </label>
                }
                {
                  <div data-s-353545cb3="" className="components-admin-user-user-balance-modal__panel-4">
                    {
                      <div data-s-353545cb3="" className="components-admin-user-user-balance-modal__panel-5">
                        {
                          <div
                            data-s-353545cb3=""
                            className="components-admin-user-user-balance-modal__panel-6"
                          >
                            {<Icon {...ui.props({ 'data-s-353545cb3': '', name: 'points', size: 'sm' })} />}
                          </div>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-353545cb3': '',
                                id: 'balance-amount',
                                type: 'number',
                                step: 'any',
                                min: '0',
                                required: true,
                                className: 'components-admin-user-user-balance-modal__field input',
                              },
                              ui.control(
                                'input',
                                'number',
                                $.form.amount,
                                ($next: any) => {
                                  $.form.amount = $next
                                },
                                ['number'],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </div>
                    }
                    {ctx.props.operation === 'subtract' ? (
                      <LiquidButton
                        {...ui.props({
                          'data-s-353545cb3': '',
                          variant: 'outline',
                          type: 'button',
                          onClick: $.fillAllBalance,
                          className: 'components-admin-user-user-balance-modal__action btn btn-secondary',
                        })}
                      >
                        {ui.text($.t('admin.users.withdrawAll'))}
                      </LiquidButton>
                    ) : null}
                  </div>
                }
              </div>
            }
            {ctx.props.operation === 'add' ? (
              <div data-s-353545cb3="">
                {
                  <label data-s-353545cb3="" className="input-label">
                    {ui.text($.t('admin.users.balanceType'))}
                  </label>
                }
                {
                  <Select
                    {...ui.props({
                      'data-s-353545cb3': '',
                      options: [
                        {
                          value: 'recharge',
                          label: $.t('admin.users.rechargeBalance'),
                        },
                        {
                          value: 'bonus',
                          label: $.t('admin.users.bonusBalance'),
                        },
                      ],
                      modelValue: $.form.balanceType,
                      onUpdateModelValue: ($next: any) => {
                        $.form.balanceType = $next
                      },
                    })}
                  />
                }
              </div>
            ) : null}
            {
              <div data-s-353545cb3="">
                {
                  <label data-s-353545cb3="" className="input-label">
                    {ui.text($.t('admin.users.notes'))}
                  </label>
                }
                {
                  <textarea
                    {...ui.dom(
                      { 'data-s-353545cb3': '', rows: '3', className: 'input' },
                      ui.control(
                        'textarea',
                        '',
                        $.form.notes,
                        ($next: any) => {
                          $.form.notes = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
              </div>
            }
            {$.isRecharge && $.tiersLoading ? (
              <div data-s-353545cb3="" role="status">
                {ui.text($.t('common.loading'))}
              </div>
            ) : $.isRecharge && $.tiersFailed ? (
              <div data-s-353545cb3="" role="alert">
                {<p data-s-353545cb3="">{ui.text($.t('admin.users.rechargeBonusLoadFailed'))}</p>}
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-353545cb3': '',
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      onClick: $.loadBonusTiers,
                    })}
                  >
                    {ui.text($.t('common.retry'))}
                  </LiquidButton>
                }
              </div>
            ) : null}
            {$.form.amount > 0 && (!$.isRecharge || (!$.tiersLoading && !$.tiersFailed)) ? (
              <div
                data-s-353545cb3=""
                className="components-admin-user-user-balance-modal__panel-7 recharge-summary"
              >
                {$.isRecharge ? (
                  <div data-s-353545cb3="" className="recharge-summary__row">
                    {
                      <span data-s-353545cb3="" className="components-admin-user-user-balance-modal__text-2">
                        {ui.text($.t('admin.users.rechargeTierBonus'))}
                        {': '}
                        {$.bonusPoints > 0 ? (
                          <small data-s-353545cb3="" className="recharge-summary__validity">
                            {ui.text($.t('admin.users.rechargeTierBonusValidity'))}
                          </small>
                        ) : null}
                      </span>
                    }
                    {
                      <span
                        data-s-353545cb3=""
                        className="components-admin-user-user-balance-modal__text-3 recharge-summary__amount"
                      >
                        {ui.text($.formatPoints($.bonusPoints))}
                      </span>
                    }
                  </div>
                ) : null}
                {
                  <div data-s-353545cb3="" className="recharge-summary__row">
                    {
                      <span data-s-353545cb3="" className="components-admin-user-user-balance-modal__text-2">
                        {ui.text($.t('admin.users.newBalance'))}
                        {':'}
                      </span>
                    }
                    {
                      <span
                        data-s-353545cb3=""
                        className="components-admin-user-user-balance-modal__text-3 recharge-summary__amount"
                      >
                        {ui.text($.formatPoints($.calculateNewBalance()))}
                      </span>
                    }
                  </div>
                }
              </div>
            ) : null}
          </form>
        ) : null}
      </BaseDialog>
    )
  },
)
