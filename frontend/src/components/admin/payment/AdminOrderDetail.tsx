import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import type { PaymentOrder } from '@/types/payment'
import {
  statusBadgeClass,
  canDirectRefund,
  formatOrderDateTime,
  rechargeBasePoints,
  rechargeBonusPoints,
  rechargeCreditedPoints,
  rechargeFeeAmount,
  rechargePrincipalAmount,
} from '@/components/payment/orderUtils'
import { formatCNY, formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'AdminOrderDetail',
  ['show', 'order'],
  ['onClose', 'onCancel', 'onRetry', 'onRefund'],
  ['show'],
  (ctx) => {
    const { t, locale } = useI18n()
    const localeCode = computed(() => String(locale.value || ''))

    const props = ctx.inputs<{
      show: boolean
      order: PaymentOrder | null
    }>()

    const baseAmount = computed(() => (props.order ? rechargePrincipalAmount(props.order) : 0))
    const feeAmount = computed(() => (props.order ? rechargeFeeAmount(props.order) : 0))
    const basePoints = computed(() => (props.order ? rechargeBasePoints(props.order) : 0))
    const bonusPoints = computed(() => (props.order ? rechargeBonusPoints(props.order) : 0))
    const creditedPoints = computed(() => (props.order ? rechargeCreditedPoints(props.order) : 0))
    const subscriptionPoints = computed(() => {
      if (!props.order) return 0
      return props.order.wallet_amount > 0 ? props.order.wallet_amount : props.order.amount
    })
    const refundedGatewayAmount = computed(() => props.order?.refunded_gateway_amount ?? 0)
    const reversedPoints = computed(() => {
      if (!props.order) return 0
      return (props.order.reversed_base_points ?? 0) + (props.order.reversed_bonus_points ?? 0)
    })
    const hasRefundSnapshot = computed(
      () => refundedGatewayAmount.value > 0 || reversedPoints.value > 0 || !!props.order?.refund_reason,
    )

    const emit = ctx.events<{
      (e: 'close'): void
      (e: 'cancel', order: PaymentOrder): void
      (e: 'retry', order: PaymentOrder): void
      (e: 'refund', order: PaymentOrder): void
    }>()

    function canRefund(order: PaymentOrder): boolean {
      return canDirectRefund(order)
    }

    function formatDateTime(dateStr: string): string {
      return formatOrderDateTime(dateStr)
    }

    const $ = ui.bindings({
      t,
      emit,
      statusBadgeClass,
      formatCNY,
      baseAmount,
      localeCode,
      feeAmount,
      formatPoints,
      basePoints,
      bonusPoints,
      creditedPoints,
      subscriptionPoints,
      formatDateTime,
      refundedGatewayAmount,
      reversedPoints,
      hasRefundSnapshot,
      canRefund,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('payment.admin.orderDetail'),
          width: 'wide',
          onClose: () => {
            $.emit('close')
          },
        })}
      >
        {ctx.props.order ? (
          <div className="components-admin-payment-admin-order-detail__panel">
            {
              <div className="components-admin-payment-admin-order-detail__panel-2">
                {
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.orderId'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-2">
                        {'#'}
                        {ui.text(ctx.props.order.id)}
                      </p>
                    }
                  </div>
                }
                {
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.status'))}
                      </p>
                    }
                    {
                      <span {...ui.dom({ className: ['badge', $.statusBadgeClass(ctx.props.order.status)] })}>
                        {ui.text(
                          $.t(
                            'payment.status.' + ctx.props.order.status.toLowerCase(),
                            ctx.props.order.status,
                          ),
                        )}
                      </span>
                    }
                  </div>
                }
                {ctx.props.order.order_type === 'balance' ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.baseAmount'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text($.formatCNY($.baseAmount, $.localeCode))}
                      </p>
                    }
                  </div>
                ) : null}
                {ctx.props.order.order_type === 'balance' && $.feeAmount > 0 ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.fee'))}
                        {' ('}
                        {ui.text(ctx.props.order.fee_rate)}
                        {'%)'}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text($.formatCNY($.feeAmount, $.localeCode))}
                      </p>
                    }
                  </div>
                ) : null}
                {ctx.props.order.order_type === 'balance' ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.payAmount'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text($.formatCNY(ctx.props.order.pay_amount, $.localeCode))}
                      </p>
                    }
                  </div>
                ) : null}
                {ctx.props.order.order_type === 'balance' ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.basePoints'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text($.formatPoints($.basePoints, $.localeCode))}
                      </p>
                    }
                  </div>
                ) : null}
                {ctx.props.order.order_type === 'balance' && $.bonusPoints > 0 ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.bonusPoints'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text($.formatPoints($.bonusPoints, $.localeCode))}
                      </p>
                    }
                  </div>
                ) : null}
                {ctx.props.order.order_type === 'balance' ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.creditedPoints'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text($.formatPoints($.creditedPoints, $.localeCode))}
                      </p>
                    }
                  </div>
                ) : (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.pointsPaid'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text($.formatPoints($.subscriptionPoints, $.localeCode))}
                      </p>
                    }
                  </div>
                )}
                {ctx.props.order.order_type === 'subscription' &&
                (ctx.props.order.subscription_reset_card_count ?? 0) > 0 ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.planCard.resetCards'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-3">
                        {ui.text(
                          $.t('payment.planCard.resetCardsValue', {
                            count: ctx.props.order.subscription_reset_card_count,
                            days: ctx.props.order.subscription_reset_card_validity_days ?? 30,
                          }),
                        )}
                      </p>
                    }
                  </div>
                ) : null}
                {
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.paymentMethod'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-4">
                        {ui.text(
                          $.t(
                            'payment.methods.' + ctx.props.order.payment_type,
                            ctx.props.order.payment_type,
                          ),
                        )}
                      </p>
                    }
                  </div>
                }
                {
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.admin.orderType'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-4">
                        {ui.text(
                          $.t(
                            'payment.admin.' + ctx.props.order.order_type + 'Order',
                            ctx.props.order.order_type,
                          ),
                        )}
                      </p>
                    }
                  </div>
                }
                {
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.userId'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-4">
                        {'#'}
                        {ui.text(ctx.props.order.user_id)}
                      </p>
                    }
                  </div>
                }
                {
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.orders.createdAt'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-4">
                        {ui.text($.formatDateTime(ctx.props.order.created_at))}
                      </p>
                    }
                  </div>
                }
                {
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.admin.expiresAt'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-4">
                        {ui.text($.formatDateTime(ctx.props.order.expires_at))}
                      </p>
                    }
                  </div>
                }
                {ctx.props.order.paid_at ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.admin.paidAt'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-4">
                        {ui.text($.formatDateTime(ctx.props.order.paid_at))}
                      </p>
                    }
                  </div>
                ) : null}
                {ctx.props.order.completed_at ? (
                  <div>
                    {
                      <p className="components-admin-payment-admin-order-detail__description">
                        {ui.text($.t('payment.admin.completedAt'))}
                      </p>
                    }
                    {
                      <p className="components-admin-payment-admin-order-detail__description-4">
                        {ui.text($.formatDateTime(ctx.props.order.completed_at))}
                      </p>
                    }
                  </div>
                ) : null}
              </div>
            }
            {$.hasRefundSnapshot ? (
              <div className="components-admin-payment-admin-order-detail__panel-3">
                {
                  <h4 className="components-admin-payment-admin-order-detail__heading">
                    {ui.text($.t('payment.admin.refundInfo'))}
                  </h4>
                }
                {
                  <div className="components-admin-payment-admin-order-detail__panel-4">
                    {$.refundedGatewayAmount > 0 ? (
                      <div>
                        {
                          <span className="components-admin-payment-admin-order-detail__text">
                            {ui.text($.t('payment.admin.gatewayRefundAmount'))}
                            {':'}
                          </span>
                        }
                        {
                          <span className="components-admin-payment-admin-order-detail__text-2">
                            {ui.text($.formatCNY($.refundedGatewayAmount, $.localeCode))}
                          </span>
                        }
                      </div>
                    ) : null}
                    {$.reversedPoints > 0 ? (
                      <div>
                        {
                          <span className="components-admin-payment-admin-order-detail__text">
                            {ui.text($.t('payment.admin.reversedPoints'))}
                            {':'}
                          </span>
                        }
                        {
                          <span className="components-admin-payment-admin-order-detail__text-2">
                            {ui.text($.formatPoints($.reversedPoints, $.localeCode))}
                          </span>
                        }
                      </div>
                    ) : null}
                    {ctx.props.order.refund_reason ? (
                      <div className="components-admin-payment-admin-order-detail__panel-5">
                        {
                          <span className="components-admin-payment-admin-order-detail__text">
                            {ui.text($.t('payment.admin.refundReason'))}
                            {':'}
                          </span>
                        }
                        {
                          <span className="components-admin-payment-admin-order-detail__text-3">
                            {ui.text(ctx.props.order.refund_reason)}
                          </span>
                        }
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            ) : null}
            {
              <div className="components-admin-payment-admin-order-detail__panel-6">
                {ctx.props.order.status === 'PENDING' ? (
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      onClick: () => {
                        $.emit('cancel', ctx.props.order)
                      },
                      className: 'components-admin-payment-admin-order-detail__action btn btn-sm',
                    })}
                  >
                    {ui.text($.t('payment.orders.cancel'))}
                  </LiquidButton>
                ) : null}
                {ctx.props.order.status === 'FAILED' ? (
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      size: 'sm',
                      onClick: () => {
                        $.emit('retry', ctx.props.order)
                      },
                      className: 'btn btn-sm btn-secondary',
                    })}
                  >
                    {ui.text($.t('payment.admin.retry'))}
                  </LiquidButton>
                ) : null}
                {$.canRefund(ctx.props.order) ? (
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      onClick: () => {
                        $.emit('refund', ctx.props.order)
                      },
                      className: 'components-admin-payment-admin-order-detail__action-2 btn btn-sm',
                    })}
                  >
                    {ui.text($.t('payment.admin.refund'))}
                  </LiquidButton>
                ) : null}
              </div>
            }
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)
