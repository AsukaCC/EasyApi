import { LiquidButton, LiquidInput, LiquidTextarea } from '@/components/liquid'
import { reactive, computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import type { PaymentOrder } from '@/types/payment'
import {
  formatOrderDateTime,
  rechargeCreditedPoints,
  rechargePrincipalAmount,
} from '@/components/payment/orderUtils'
import { formatCNY, formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'AdminRefundDialog',
  ['show', 'order', 'submitting'],
  ['onConfirm', 'onCancel'],
  ['show', 'submitting'],
  (ctx) => {
    const { t, locale } = useI18n()
    const localeCode = computed(() => String(locale.value || ''))

    const props = ctx.inputs<{
      show: boolean
      order: PaymentOrder | null
      submitting?: boolean
    }>()

    const emit = ctx.events<{
      (e: 'confirm', data: { principal_amount: number; reason: string; idempotency_key: string }): void
      (e: 'cancel'): void
    }>()

    const form = reactive({
      principal_amount: 0,
      reason: '',
    })
    const idempotencyKey = ref('')

    // In REFUND_REQUESTED / REFUND_PENDING status, refund_amount is requested/pending, not actually refunded.
    // Only PARTIALLY_REFUNDED / REFUNDED have real refund amounts.
    const actuallyRefunded = computed(() => {
      if (!props.order) return 0
      if (props.order.refunded_principal_amount != null) return props.order.refunded_principal_amount
      const s = props.order.status
      if (s === 'PARTIALLY_REFUNDED' || s === 'REFUNDED') return props.order.refund_amount || 0
      return 0
    })

    const maxRefundable = computed(() => {
      if (!props.order) return 0
      return Math.max(rechargePrincipalAmount(props.order) - actuallyRefunded.value, 0)
    })
    const orderCreditedPoints = computed(() => (props.order ? rechargeCreditedPoints(props.order) : 0))
    const pointsToReverse = computed(() => {
      if (!props.order) return 0
      const principal = rechargePrincipalAmount(props.order)
      if (principal <= 0) return 0
      return orderCreditedPoints.value * Math.min(Math.max(form.principal_amount / principal, 0), 1)
    })

    function createAdminRefundIdempotencyKey(orderId: string): string {
      const randomPart =
        globalThis.crypto?.randomUUID?.() || `${Date.now()}-${Math.random().toString(16).slice(2)}`
      return `admin-refund-${orderId}-${randomPart}`
    }

    watch(
      () => props.show,
      (val) => {
        if (val && props.order) {
          idempotencyKey.value = createAdminRefundIdempotencyKey(props.order.id)
          // For REFUND_REQUESTED, pre-fill with the requested amount
          if (props.order.status === 'REFUND_REQUESTED' && props.order.refund_amount) {
            form.principal_amount = props.order.refund_amount
          } else {
            form.principal_amount = maxRefundable.value
          }
          form.reason = props.order.refund_request_reason || ''
        } else if (!val) {
          idempotencyKey.value = ''
        }
      },
      { immediate: true },
    )

    function formatDateTime(dateStr: string): string {
      return formatOrderDateTime(dateStr)
    }

    function handleSubmit() {
      if (form.principal_amount <= 0 || form.principal_amount > maxRefundable.value || !props.order) return
      if (!idempotencyKey.value) idempotencyKey.value = createAdminRefundIdempotencyKey(props.order.id)
      emit('confirm', { ...form, idempotency_key: idempotencyKey.value })
    }

    const $ = ui.bindings({
      t,
      emit,
      form,
      handleSubmit,
      formatDateTime,
      formatPoints,
      orderCreditedPoints,
      localeCode,
      formatCNY,
      actuallyRefunded,
      pointsToReverse,
      maxRefundable,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('payment.admin.refundOrder'),
          width: 'normal',
          onClose: () => {
            $.emit('cancel')
          },
          slots: {
            footer: () => (
              <div className="components-admin-payment-admin-refund-dialog__panel-16">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      type: 'button',
                      onClick: () => {
                        $.emit('cancel')
                      },
                      className: '',
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <button
                    {...ui.dom({
                      type: 'submit',
                      form: 'refund-form',
                      disabled: ctx.props.submitting || $.form.principal_amount <= 0,
                      className: 'components-admin-payment-admin-refund-dialog__element',
                    })}
                  >
                    {ui.text(
                      ctx.props.submitting ? $.t('common.processing') : $.t('payment.admin.confirmRefund'),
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
              id: 'refund-form',
              onSubmit: ui.event(['prevent'], $.handleSubmit),
              className: 'components-admin-payment-admin-refund-dialog__form',
            })}
          >
            {ctx.props.order?.refund_requested_at || ctx.props.order?.refund_request_reason ? (
              <div className="components-admin-payment-admin-refund-dialog__panel">
                {
                  <div className="components-admin-payment-admin-refund-dialog__panel-2">
                    {
                      <svg
                        className="components-admin-payment-admin-refund-dialog__icon"
                        fill="none"
                        viewBox="0 0 24 24"
                        stroke="currentColor"
                      >
                        {
                          <path
                            {...ui.dom({
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z',
                            })}
                          />
                        }
                      </svg>
                    }{' '}
                    {ui.text($.t('payment.admin.refundRequestInfo'))}
                  </div>
                }
                {ctx.props.order?.refund_requested_at ? (
                  <div className="components-admin-payment-admin-refund-dialog__panel-3">
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text">
                        {ui.text($.t('payment.admin.refundRequestedAt'))}
                      </span>
                    }
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-2">
                        {ui.text($.formatDateTime(ctx.props.order.refund_requested_at))}
                      </span>
                    }
                  </div>
                ) : null}
                {ctx.props.order?.refund_request_reason ? (
                  <div className="components-admin-payment-admin-refund-dialog__panel-4">
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text">
                        {ui.text($.t('payment.admin.refundRequestReason'))}
                        {':'}
                      </span>
                    }
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-3">
                        {ui.text(ctx.props.order.refund_request_reason)}
                      </span>
                    }
                  </div>
                ) : null}
              </div>
            ) : null}
            {
              <div className="components-admin-payment-admin-refund-dialog__panel-5">
                {
                  <div className="components-admin-payment-admin-refund-dialog__panel-6">
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-4">
                        {ui.text($.t('payment.orders.orderId'))}
                      </span>
                    }
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-5">
                        {'#'}
                        {ui.text(ctx.props.order?.id)}
                      </span>
                    }
                  </div>
                }
                {
                  <div className="components-admin-payment-admin-refund-dialog__panel-7">
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-4">
                        {ui.text($.t('payment.orders.creditedPoints'))}
                      </span>
                    }
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-6">
                        {ui.text($.formatPoints($.orderCreditedPoints, $.localeCode))}
                      </span>
                    }
                  </div>
                }
                {
                  <div className="components-admin-payment-admin-refund-dialog__panel-7">
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-4">
                        {ui.text($.t('payment.orders.payAmount'))}
                      </span>
                    }
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-6">
                        {ui.text($.formatCNY(ctx.props.order?.pay_amount ?? 0, $.localeCode))}
                      </span>
                    }
                  </div>
                }
                {$.actuallyRefunded > 0 ? (
                  <div className="components-admin-payment-admin-refund-dialog__panel-7">
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-4">
                        {ui.text($.t('payment.admin.alreadyRefunded'))}
                      </span>
                    }
                    {
                      <span className="components-admin-payment-admin-refund-dialog__text-7">
                        {ui.text($.formatCNY($.actuallyRefunded, $.localeCode))}
                      </span>
                    }
                  </div>
                ) : null}
              </div>
            }
            {
              <div className="components-admin-payment-admin-refund-dialog__panel-9">
                {
                  <div className="components-admin-payment-admin-refund-dialog__panel-10">
                    {
                      <div className="components-admin-payment-admin-refund-dialog__text-4">
                        {ui.text($.t('payment.admin.pointsToReverse'))}
                      </div>
                    }
                    {
                      <div className="components-admin-payment-admin-refund-dialog__panel-11">
                        {ui.text($.formatPoints($.pointsToReverse, $.localeCode))}
                      </div>
                    }
                  </div>
                }
                {
                  <p className="components-admin-payment-admin-refund-dialog__text-8">
                    {ui.text($.t('payment.admin.pointsReverseAutomaticHint'))}
                  </p>
                }
              </div>
            }
            {
              <div>
                {<label className="input-label">{ui.text($.t('payment.admin.refundAmount'))}</label>}
                {
                  <div className="components-admin-payment-admin-refund-dialog__panel-14">
                    {<span className="components-admin-payment-admin-refund-dialog__text-9">{'¥'}</span>}
                    {
                      <LiquidInput
                        {...ui.dom(
                          {
                            type: 'number',
                            step: '0.01',
                            min: '0.01',
                            max: $.maxRefundable,
                            className: 'components-admin-payment-admin-refund-dialog__field-2 input',
                            required: true,
                          },
                          ui.control(
                            'input',
                            'number',
                            $.form.principal_amount,
                            ($next: any) => {
                              $.form.principal_amount = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </div>
                }
                {
                  <p className="components-admin-payment-admin-refund-dialog__description">
                    {ui.text($.t('payment.admin.maxRefundable'))}
                    {': '}
                    {ui.text($.formatCNY($.maxRefundable, $.localeCode))}
                  </p>
                }
              </div>
            }
            {
              <div>
                {<label className="input-label">{ui.text($.t('payment.admin.refundReason'))}</label>}
                {
                  <LiquidTextarea
                    {...ui.dom(
                      {
                        rows: '3',
                        className: 'input',
                        placeholder: $.t('payment.admin.refundReasonPlaceholder'),
                        required: true,
                      },
                      ui.control(
                        'textarea',
                        '',
                        $.form.reason,
                        ($next: any) => {
                          $.form.reason = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
              </div>
            }
          </form>
        }
      </BaseDialog>
    )
  },
)
