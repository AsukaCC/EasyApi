import { LiquidButton } from '@/components/liquid'
import { ref, reactive, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { PaymentOrder } from '@/types/payment'
import type { Column } from '@/components/common/types'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import {
  statusBadgeClass,
  canDirectRefund,
  formatOrderDateTime,
  rechargeCreditedPoints,
} from '@/components/payment/orderUtils'
import { formatCNY, formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'AdminOrderTable',
  ['orders', 'loading', 'page', 'pageSize', 'total'],
  [
    'onDetail',
    'onCancel',
    'onRetry',
    'onRefund',
    'onRefresh',
    'onUpdatePage',
    'onUpdatePageSize',
    'onFilter',
  ],
  ['loading'],
  (ctx) => {
    const { t, locale } = useI18n()
    const localeCode = computed(() => String(locale.value || ''))

    ctx.inputs<{
      orders: PaymentOrder[]
      loading: boolean
      page: number
      pageSize: number
      total: number
    }>()

    const emit = ctx.events<{
      (e: 'detail', order: PaymentOrder): void
      (e: 'cancel', order: PaymentOrder): void
      (e: 'retry', order: PaymentOrder): void
      (e: 'refund', order: PaymentOrder): void
      (e: 'refresh'): void
      (e: 'update:page', page: number): void
      (e: 'update:pageSize', size: number): void
      (
        e: 'filter',
        filters: { keyword?: string; status?: string; payment_type?: string; order_type?: string },
      ): void
    }>()

    const searchQuery = ref('')
    const filters = reactive({ status: '', payment_type: '', order_type: '' })
    function subscriptionPoints(order: PaymentOrder): number {
      return order.wallet_amount > 0 ? order.wallet_amount : order.amount
    }

    let debounceTimer: ReturnType<typeof setTimeout> | null = null
    function handleSearch() {
      if (debounceTimer) clearTimeout(debounceTimer)
      debounceTimer = setTimeout(() => emitFiltersChanged(), 300)
    }

    function emitFiltersChanged() {
      emit('filter', {
        keyword: searchQuery.value || undefined,
        status: filters.status || undefined,
        payment_type: filters.payment_type || undefined,
        order_type: filters.order_type || undefined,
      })
    }

    const columns = computed<Column[]>(() => [
      { key: 'id', label: t('payment.orders.orderId') },
      { key: 'user_id', label: t('payment.orders.userId') },
      { key: 'pay_amount', label: t('payment.orders.payAmount') },
      { key: 'payment_type', label: t('payment.orders.paymentMethod') },
      { key: 'status', label: t('payment.orders.status') },
      { key: 'order_type', label: t('payment.orders.orderType') },
      { key: 'created_at', label: t('payment.orders.createdAt') },
      { key: 'actions', label: t('payment.orders.actions') },
    ])

    const statusFilterOptions = computed(() => [
      { value: '', label: t('payment.admin.allStatuses') },
      { value: 'PENDING', label: t('payment.status.pending') },
      { value: 'PAID', label: t('payment.status.paid') },
      { value: 'COMPLETED', label: t('payment.status.completed') },
      { value: 'EXPIRED', label: t('payment.status.expired') },
      { value: 'CANCELLED', label: t('payment.status.cancelled') },
      { value: 'FAILED', label: t('payment.status.failed') },
      { value: 'REFUNDED', label: t('payment.status.refunded') },
      { value: 'REFUND_REQUESTED', label: t('payment.status.refund_requested') },
      { value: 'REFUND_PENDING', label: t('payment.status.refund_pending') },
      { value: 'REFUND_FAILED', label: t('payment.status.refund_failed') },
    ])

    const paymentTypeFilterOptions = computed(() => [
      { value: '', label: t('payment.admin.allPaymentTypes') },
      { value: 'alipay', label: t('payment.methods.alipay') },
      { value: 'wxpay', label: t('payment.methods.wxpay') },
      { value: 'stripe', label: t('payment.methods.stripe') },
      { value: 'airwallex', label: t('payment.methods.airwallex') },
    ])

    const orderTypeFilterOptions = computed(() => [
      { value: '', label: t('payment.admin.allOrderTypes') },
      { value: 'balance', label: t('payment.admin.balanceOrder') },
      { value: 'subscription', label: t('payment.admin.subscriptionOrder') },
    ])

    function canRefundRow(order: PaymentOrder): boolean {
      return canDirectRefund(order)
    }

    function formatDateTime(dateStr: string): string {
      return formatOrderDateTime(dateStr)
    }

    const $ = ui.bindings({
      t,
      handleSearch,
      searchQuery,
      statusFilterOptions,
      emitFiltersChanged,
      filters,
      paymentTypeFilterOptions,
      orderTypeFilterOptions,
      emit,
      columns,
      formatCNY,
      localeCode,
      formatPoints,
      subscriptionPoints,
      rechargeCreditedPoints,
      statusBadgeClass,
      formatDateTime,
      canRefundRow,
    })
    return () => (
      <div className="components-admin-payment-admin-order-table__panel">
        {
          <div className="components-admin-payment-admin-order-table__panel-2 card">
            {
              <div className="components-admin-payment-admin-order-table__panel-3">
                {
                  <div className="components-admin-payment-admin-order-table__panel-4">
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'text',
                            placeholder: $.t('payment.admin.searchOrders'),
                            className: 'input',
                            onInput: $.handleSearch,
                          },
                          ui.control(
                            'input',
                            'text',
                            $.searchQuery,
                            ($next: any) => {
                              $.searchQuery = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </div>
                }
                {
                  <Select
                    {...ui.props({
                      options: $.statusFilterOptions,
                      className: 'components-admin-payment-admin-order-table__field',
                      onChange: $.emitFiltersChanged,
                      modelValue: $.filters.status,
                      onUpdateModelValue: ($next: any) => {
                        $.filters.status = $next
                      },
                    })}
                  />
                }
                {
                  <Select
                    {...ui.props({
                      options: $.paymentTypeFilterOptions,
                      className: 'components-admin-payment-admin-order-table__field-2',
                      onChange: $.emitFiltersChanged,
                      modelValue: $.filters.payment_type,
                      onUpdateModelValue: ($next: any) => {
                        $.filters.payment_type = $next
                      },
                    })}
                  />
                }
                {
                  <Select
                    {...ui.props({
                      options: $.orderTypeFilterOptions,
                      className: 'components-admin-payment-admin-order-table__field',
                      onChange: $.emitFiltersChanged,
                      modelValue: $.filters.order_type,
                      onUpdateModelValue: ($next: any) => {
                        $.filters.order_type = $next
                      },
                    })}
                  />
                }
                {
                  <div className="components-admin-payment-admin-order-table__panel-5">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          onClick: () => {
                            $.emit('refresh')
                          },
                          disabled: ctx.props.loading,
                          className: 'btn btn-secondary',
                          title: $.t('common.refresh'),
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'refresh',
                              size: 'md',
                              className: ctx.props.loading
                                ? 'components-admin-payment-admin-order-table__icon'
                                : '',
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            }
          </div>
        }
        {
          <DataTable
            {...ui.props({
              columns: $.columns,
              data: ctx.props.orders,
              loading: ctx.props.loading,
              slots: {
                'cell-id': ({ value }: any) => (
                  <span className="components-admin-payment-admin-order-table__text">
                    {'#'}
                    {ui.text(value)}
                  </span>
                ),
                'cell-user_id': ({ value }: any) => (
                  <span className="components-admin-payment-admin-order-table__text-2">
                    {'#'}
                    {ui.text(value)}
                  </span>
                ),
                'cell-pay_amount': ({ row }: any) => (
                  <div className="components-admin-payment-admin-order-table__panel-6">
                    {
                      <span className="components-admin-payment-admin-order-table__text-3">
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
                          className: 'components-admin-payment-admin-order-table__text-4',
                          title: $.t('payment.orders.fee') + ': ' + row.fee_rate + '%',
                        })}
                      >
                        {' ('}
                        {ui.text(row.fee_rate)}
                        {'%) '}
                      </span>
                    ) : null}
                    {row.order_type === 'balance' ? (
                      <div className="components-admin-payment-admin-order-table__panel-7">
                        {ui.text($.t('payment.orders.creditedPoints'))}
                        {': '}
                        {ui.text($.formatPoints($.rechargeCreditedPoints(row), $.localeCode))}
                      </div>
                    ) : (row.subscription_reset_card_count ?? 0) > 0 ? (
                      <div className="components-admin-payment-admin-order-table__panel-7">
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
                  <span className="components-admin-payment-admin-order-table__text-5">
                    {ui.text($.t('payment.methods.' + value, value))}
                  </span>
                ),
                'cell-status': ({ value }: any) => (
                  <span {...ui.dom({ className: ['badge', $.statusBadgeClass(value)] })}>
                    {ui.text($.t('payment.status.' + value.toLowerCase(), value))}
                  </span>
                ),
                'cell-order_type': ({ value }: any) => (
                  <span className="components-admin-payment-admin-order-table__text-5">
                    {ui.text($.t('payment.admin.' + value + 'Order', value))}
                  </span>
                ),
                'cell-created_at': ({ value }: any) => (
                  <span className="components-admin-payment-admin-order-table__text-6">
                    {ui.text($.formatDateTime(value))}
                  </span>
                ),
                'cell-actions': ({ row }: any) => (
                  <div className="components-admin-payment-admin-order-table__panel-8">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          onClick: () => {
                            $.emit('detail', row)
                          },
                          className: 'components-admin-payment-admin-order-table__action',
                        })}
                      >
                        {<Icon {...ui.props({ name: 'eye', size: 'sm' })} />}
                        {
                          <span className="components-admin-payment-admin-order-table__text-7">
                            {ui.text($.t('common.view'))}
                          </span>
                        }
                      </LiquidButton>
                    }
                    {row.status === 'PENDING' ? (
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          onClick: () => {
                            $.emit('cancel', row)
                          },
                          className: 'components-admin-payment-admin-order-table__action-2',
                        })}
                      >
                        {<Icon {...ui.props({ name: 'x', size: 'sm' })} />}
                        {
                          <span className="components-admin-payment-admin-order-table__text-7">
                            {ui.text($.t('payment.orders.cancel'))}
                          </span>
                        }
                      </LiquidButton>
                    ) : null}
                    {row.status === 'FAILED' ? (
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          onClick: () => {
                            $.emit('retry', row)
                          },
                          className: 'components-admin-payment-admin-order-table__action-3',
                        })}
                      >
                        {<Icon {...ui.props({ name: 'refresh', size: 'sm' })} />}
                        {
                          <span className="components-admin-payment-admin-order-table__text-7">
                            {ui.text($.t('payment.admin.retry'))}
                          </span>
                        }
                      </LiquidButton>
                    ) : null}
                    {$.canRefundRow(row) ? (
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          onClick: () => {
                            $.emit('refund', row)
                          },
                          className: 'components-admin-payment-admin-order-table__action-4',
                        })}
                      >
                        {<Icon {...ui.props({ name: 'dollar', size: 'sm' })} />}
                        {
                          <span className="components-admin-payment-admin-order-table__text-7">
                            {ui.text($.t('payment.admin.refund'))}
                          </span>
                        }
                      </LiquidButton>
                    ) : null}
                  </div>
                ),
              },
            })}
          />
        }
        {ctx.props.total > 0 ? (
          <Pagination
            {...ui.props({
              page: ctx.props.page,
              total: ctx.props.total,
              pageSize: ctx.props.pageSize,
              onUpdatePage: ($event: any) => {
                $.emit('update:page', $event)
              },
              onUpdatePageSize: ($event: any) => {
                $.emit('update:pageSize', $event)
              },
            })}
          />
        ) : null}
      </div>
    )
  },
)
