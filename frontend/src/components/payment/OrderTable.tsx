import { formatDateWithOptions } from '@/utils/datetime'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { PaymentOrder } from '@/types/payment'
import type { Column } from '@/components/common/types'
import DataTable from '@/components/common/DataTable'
import OrderStatusBadge from '@/components/payment/OrderStatusBadge'
import { rechargeCreditedPoints } from '@/components/payment/orderUtils'
import { formatCNY, formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'OrderTable',
  ['orders', 'loading', 'showUser'],
  [],
  ['loading', 'showUser'],
  (ctx) => {
    const { t, locale } = useI18n()
    const localeCode = computed(() => String(locale.value || ''))

    const props = ctx.inputs<{
      orders: PaymentOrder[]
      loading: boolean
      showUser?: boolean
    }>()

    function formatDate(dateStr: string) {
      return formatDateWithOptions(new Date(dateStr), undefined, undefined)
    }

    function subscriptionPoints(order: PaymentOrder): number {
      return order.wallet_amount > 0 ? order.wallet_amount : order.amount
    }

    const columns = computed((): Column[] => {
      const cols: Column[] = [
        { key: 'id', label: t('payment.orders.orderId') },
        { key: 'out_trade_no', label: t('payment.orders.orderNo') },
      ]
      if (props.showUser) {
        cols.push({ key: 'user_email', label: t('payment.admin.colUser') })
      }
      cols.push(
        { key: 'pay_amount', label: t('payment.orders.payAmount') },
        { key: 'payment_type', label: t('payment.orders.paymentMethod') },
        { key: 'status', label: t('payment.orders.status') },
        { key: 'created_at', label: t('payment.orders.createdAt') },
        { key: 'actions', label: t('common.actions') },
      )
      return cols
    })

    const $ = ui.bindings({
      columns,
      formatCNY,
      localeCode,
      formatPoints,
      subscriptionPoints,
      t,
      rechargeCreditedPoints,
      formatDate,
    })
    return () => (
      <DataTable
        {...ui.props({
          columns: $.columns,
          data: ctx.props.orders,
          loading: ctx.props.loading,
          slots: {
            'cell-id': ({ value }: any) => (
              <span className="components-payment-order-table__text">
                {'#'}
                {ui.text(value)}
              </span>
            ),
            'cell-out_trade_no': ({ value }: any) => (
              <span className="components-payment-order-table__text-2">{ui.text(value)}</span>
            ),
            ...(ctx.props.showUser
              ? {
                  'cell-user_email': ({ value, row }: any) => (
                    <div className="components-payment-order-table__panel">
                      {
                        <span className="components-payment-order-table__text-3">
                          {ui.text(value || row.user_name || '#' + row.user_id)}
                        </span>
                      }
                      {row.user_notes ? (
                        <span className="components-payment-order-table__text-4">
                          {'('}
                          {ui.text(row.user_notes)}
                          {')'}
                        </span>
                      ) : null}
                    </div>
                  ),
                }
              : {}),
            'cell-pay_amount': ({ row }: any) => (
              <div className="components-payment-order-table__panel">
                {
                  <span className="components-payment-order-table__text-5">
                    {ui.text(
                      row.order_type === 'balance'
                        ? $.formatCNY(row.pay_amount, $.localeCode)
                        : $.formatPoints($.subscriptionPoints(row), $.localeCode),
                    )}
                  </span>
                }
                {row.order_type === 'balance' && row.fee_rate > 0 ? (
                  <span
                    {...ui.dom({
                      className: 'components-payment-order-table__text-4',
                      title: $.t('payment.orders.fee') + ': ' + row.fee_rate + '%',
                    })}
                  >
                    {' ('}
                    {ui.text($.t('payment.orders.fee'))} {ui.text(row.fee_rate)}
                    {'%) '}
                  </span>
                ) : null}
                {row.order_type === 'balance' ? (
                  <div className="components-payment-order-table__panel-2">
                    {ui.text($.t('payment.orders.creditedPoints'))}
                    {': '}
                    {ui.text($.formatPoints($.rechargeCreditedPoints(row), $.localeCode))}
                  </div>
                ) : (row.subscription_reset_card_count ?? 0) > 0 ? (
                  <div className="components-payment-order-table__panel-2">
                    {ui.text($.t('payment.planCard.resetCards'))}
                    {': '}
                    {ui.text(
                      $.t('payment.planCard.resetCardsValue', {
                        count: row.subscription_reset_card_count,
                        days: row.subscription_reset_card_validity_days ?? 30,
                      }),
                    )}
                  </div>
                ) : null}
              </div>
            ),
            'cell-payment_type': ({ value }: any) => (
              <span className="components-payment-order-table__text-6">
                {ui.text($.t('payment.methods.' + value, value))}
              </span>
            ),
            'cell-status': ({ value }: any) => <OrderStatusBadge {...ui.props({ status: value })} />,
            'cell-created_at': ({ value }: any) => (
              <span className="components-payment-order-table__text-7">{ui.text($.formatDate(value))}</span>
            ),
            'cell-actions': ({ row }: any) => ctx.slot('actions', { row: row }),
          },
        })}
      />
    )
  },
)
