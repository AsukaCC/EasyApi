import { LiquidButton } from '@/components/liquid'
import { ref, reactive, computed, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import { useAppStore } from '@/stores/app'
import { adminPaymentAPI } from '@/api/admin/payment'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { canDirectRefund, formatOrderDateTime } from '@/components/payment/orderUtils'
import type { PaymentOrder } from '@/types/payment'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import AdminRefundDialog from '@/components/admin/payment/AdminRefundDialog'
import { adminSupportTicketsAPI } from '@/api/supportTickets'
import OrderStatusBadge from '@/components/payment/OrderStatusBadge'
import OrderTable from '@/components/payment/OrderTable'
import { formatCNY, formatPoints } from '@/utils/format'
import './AdminOrdersView.css'

import * as ui from '@/ui/view'

export default ui.view('AdminOrdersView', [], [], [], (_ctx) => {
  interface AuditLog {
    id: string
    action: string
    detail: string | null
    operator: string | null
    created_at: string
  }

  const { t } = useI18n()
  const router = useRouter()
  const appStore = useAppStore()

  const ordersLoading = ref(true)
  const orders = ref<PaymentOrder[]>([])
  const orderSearch = ref('')
  const orderFilters = reactive({ status: '', payment_type: '', order_type: '' })
  const orderPagination = reactive({ page: 1, page_size: 20, total: 0 })
  const selectedOrder = ref<PaymentOrder | null>(null)
  const showDetailDialog = ref(false)
  const showRefundDialog = ref(false)
  const refundSubmitting = ref(false)
  const refundQueryingIds = ref(new Set<string>())
  const deleteTarget = ref<PaymentOrder | null>(null)
  const deleteSubmitting = ref(false)
  const orderAuditLogs = ref<AuditLog[]>([])
  function orderPoints(order: PaymentOrder): number {
    if (order.order_type === 'balance') return order.credited_points ?? order.amount
    return order.wallet_amount > 0 ? order.wallet_amount : order.amount
  }

  let debounceTimer: ReturnType<typeof setTimeout> | null = null
  function debounceLoadOrders() {
    if (debounceTimer) clearTimeout(debounceTimer)
    debounceTimer = setTimeout(() => loadOrders(), 300)
  }

  async function loadOrders() {
    ordersLoading.value = true
    try {
      const res = await adminPaymentAPI.getOrders({
        page: orderPagination.page,
        page_size: orderPagination.page_size,
        keyword: orderSearch.value || undefined,
        status: orderFilters.status || undefined,
        payment_type: orderFilters.payment_type || undefined,
        order_type: orderFilters.order_type || undefined,
      })
      orders.value = res.data.items || []
      orderPagination.total = res.data.total || 0
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      ordersLoading.value = false
    }
  }

  function handleOrderPageChange(page: number) {
    orderPagination.page = page
    loadOrders()
  }
  function handleOrderPageSizeChange(size: number) {
    orderPagination.page_size = size
    orderPagination.page = 1
    loadOrders()
  }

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

  async function showOrderDetail(order: PaymentOrder) {
    selectedOrder.value = order
    orderAuditLogs.value = []
    showDetailDialog.value = true
    try {
      const res = await adminPaymentAPI.getOrder(order.id)
      const data = res.data as unknown as Record<string, unknown>
      if (data.order) selectedOrder.value = data.order as PaymentOrder
      orderAuditLogs.value = (data.auditLogs || data.audit_logs || []) as unknown as AuditLog[]
    } catch (_err: unknown) {
      /* keep cached order data */
    }
  }

  async function handleCancelOrder(order: PaymentOrder) {
    try {
      await adminPaymentAPI.cancelOrder(order.id)
      appStore.showSuccess(t('payment.admin.orderCancelled'))
      loadOrders()
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    }
  }

  async function handleRetryOrder(order: PaymentOrder) {
    try {
      await adminPaymentAPI.retryRecharge(order.id)
      appStore.showSuccess(t('payment.admin.retrySuccess'))
      loadOrders()
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    }
  }

  async function confirmDeleteOrder() {
    if (!deleteTarget.value) return
    deleteSubmitting.value = true
    try {
      await adminPaymentAPI.deleteOrder(deleteTarget.value.id)
      appStore.showSuccess(t('payment.orderDeleted'))
      deleteTarget.value = null
      if (orders.value.length === 1 && orderPagination.page > 1) orderPagination.page -= 1
      await loadOrders()
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      deleteSubmitting.value = false
    }
  }

  function openRefundDialog(order: PaymentOrder) {
    selectedOrder.value = order
    showRefundDialog.value = true
  }

  function closeRefundDialog() {
    showRefundDialog.value = false
  }

  async function handleRefund(data: { principal_amount: number; reason: string; idempotency_key: string }) {
    if (!selectedOrder.value) return
    refundSubmitting.value = true
    try {
      const res = await adminSupportTicketsAPI.createRefund({
        order_id: selectedOrder.value.id,
        approved_principal_amount: data.principal_amount,
        message: data.reason,
      })
      const result = res.data as { ticket?: { id?: string } }
      appStore.showSuccess(t('payment.admin.refundPending'))
      closeRefundDialog()
      if (result.ticket?.id) {
        await router.push({ path: '/admin/tickets', query: { ticket: result.ticket.id } })
      } else {
        await loadOrders()
      }
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      refundSubmitting.value = false
    }
  }

  async function handleQueryRefund(order: PaymentOrder) {
    refundQueryingIds.value = new Set(refundQueryingIds.value).add(order.id)
    try {
      const res = await adminPaymentAPI.queryRefund(order.id)
      if (res.data.status === 'SUCCEEDED') {
        appStore.showSuccess(t('payment.admin.refundSuccess'))
      } else if (res.data.status !== 'FAILED') {
        appStore.showSuccess(t('payment.admin.refundPending'))
      } else {
        appStore.showError(res.data.error_message || t('common.error'))
      }
      loadOrders()
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      const next = new Set(refundQueryingIds.value)
      next.delete(order.id)
      refundQueryingIds.value = next
    }
  }

  function formatDateTime(dateStr: string): string {
    return formatOrderDateTime(dateStr)
  }

  onMounted(() => loadOrders())

  const $ = ui.bindings({
    loadOrders,
    ordersLoading,
    t,
    debounceLoadOrders,
    orderSearch,
    statusFilterOptions,
    orderFilters,
    paymentTypeFilterOptions,
    orderTypeFilterOptions,
    orders,
    showOrderDetail,
    handleCancelOrder,
    handleRetryOrder,
    deleteTarget,
    formatCNY,
    openRefundDialog,
    canDirectRefund,
    refundQueryingIds,
    handleQueryRefund,
    orderPagination,
    handleOrderPageChange,
    handleOrderPageSizeChange,
    showDetailDialog,
    selectedOrder,
    formatPoints,
    orderPoints,
    formatDateTime,
    orderAuditLogs,
    showRefundDialog,
    refundSubmitting,
    handleRefund,
    closeRefundDialog,
    deleteSubmitting,
    confirmDeleteOrder,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-b09d4341d': '',
        slots: {
          'header-actions': () => (
            <LiquidButton
              {...ui.props({
                'data-s-b09d4341d': '',
                variant: 'outline',
                onClick: $.loadOrders,
                disabled: $.ordersLoading,
                className: 'btn btn-secondary',
                title: $.t('common.refresh'),
              })}
            >
              {
                <Icon
                  {...ui.props({
                    'data-s-b09d4341d': '',
                    name: 'refresh',
                    size: 'md',
                    className: $.ordersLoading ? 'views-admin-orders-admin-orders-view__icon' : '',
                  })}
                />
              }
            </LiquidButton>
          ),
        },
      })}
    >
      {
        <TablePageLayout
          {...ui.props({
            'data-s-b09d4341d': '',
            slots: {
              filters: () => (
                <div data-s-b09d4341d="" className="toolbar-surface toolbar-row">
                  {
                    <div data-s-b09d4341d="" className="toolbar-group toolbar-group--grow">
                      {
                        <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-4">
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-b09d4341d': '',
                                  type: 'text',
                                  placeholder: $.t('payment.admin.searchOrders'),
                                  className: 'input',
                                  onInput: $.debounceLoadOrders,
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.orderSearch,
                                  ($next: any) => {
                                    $.orderSearch = $next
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
                            'data-s-b09d4341d': '',
                            options: $.statusFilterOptions,
                            className: 'views-admin-orders-admin-orders-view__field',
                            onChange: $.loadOrders,
                            modelValue: $.orderFilters.status,
                            onUpdateModelValue: ($next: any) => {
                              $.orderFilters.status = $next
                            },
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-b09d4341d': '',
                            options: $.paymentTypeFilterOptions,
                            className: 'views-admin-orders-admin-orders-view__field-2',
                            onChange: $.loadOrders,
                            modelValue: $.orderFilters.payment_type,
                            onUpdateModelValue: ($next: any) => {
                              $.orderFilters.payment_type = $next
                            },
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-b09d4341d': '',
                            options: $.orderTypeFilterOptions,
                            className: 'views-admin-orders-admin-orders-view__field',
                            onChange: $.loadOrders,
                            modelValue: $.orderFilters.order_type,
                            onUpdateModelValue: ($next: any) => {
                              $.orderFilters.order_type = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              ),
              table: () => (
                <OrderTable
                  {...ui.props({
                    'data-s-b09d4341d': '',
                    orders: $.orders,
                    loading: $.ordersLoading,
                    showUser: true,
                    slots: {
                      actions: ({ row }: any) => (
                        <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-6">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-b09d4341d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.showOrderDetail(row)
                                },
                                className: 'views-admin-orders-admin-orders-view__action',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-b09d4341d': '', name: 'eye', size: 'sm' })} />}{' '}
                              {ui.text($.t('common.view'))}
                            </LiquidButton>
                          }
                          {row.status === 'PENDING' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-b09d4341d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleCancelOrder(row)
                                },
                                className: 'views-admin-orders-admin-orders-view__action-2',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-b09d4341d': '', name: 'x', size: 'sm' })} />}{' '}
                              {ui.text($.t('payment.orders.cancel'))}
                            </LiquidButton>
                          ) : null}
                          {row.status === 'FAILED' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-b09d4341d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleRetryOrder(row)
                                },
                                className: 'views-admin-orders-admin-orders-view__action-3',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-b09d4341d': '', name: 'refresh', size: 'sm' })}
                                />
                              }{' '}
                              {ui.text($.t('payment.admin.retry'))}
                            </LiquidButton>
                          ) : null}
                          {row.status === 'CANCELLED' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-b09d4341d': '',
                                variant: 'destructive',
                                className: 'btn btn-danger btn-xs',
                                onClick: () => {
                                  $.deleteTarget = row
                                },
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-b09d4341d': '', name: 'trash', size: 'sm' })} />}{' '}
                              {ui.text($.t('common.delete'))}
                            </LiquidButton>
                          ) : null}
                          {row.status === 'REFUND_REQUESTED' && $.canDirectRefund(row) ? (
                            <>
                              {row.refund_amount ? (
                                <span
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__text"
                                >
                                  {ui.text($.formatCNY(row.refund_amount))}
                                </span>
                              ) : null}
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-b09d4341d': '',
                                    variant: 'ghost',
                                    onClick: () => {
                                      $.openRefundDialog(row)
                                    },
                                    className: 'views-admin-orders-admin-orders-view__action-4',
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-b09d4341d': '', name: 'check', size: 'sm' })}
                                    />
                                  }{' '}
                                  {ui.text($.t('payment.admin.approveRefund'))}
                                </LiquidButton>
                              }
                            </>
                          ) : row.status === 'REFUND_FAILED' && $.canDirectRefund(row) ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-b09d4341d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.openRefundDialog(row)
                                },
                                className: 'views-admin-orders-admin-orders-view__action-4',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-b09d4341d': '', name: 'refresh', size: 'sm' })}
                                />
                              }{' '}
                              {ui.text($.t('payment.admin.retryRefund'))}
                            </LiquidButton>
                          ) : row.status === 'REFUND_PENDING' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-b09d4341d': '',
                                variant: 'ghost',
                                disabled: $.refundQueryingIds.has(row.id),
                                onClick: () => {
                                  $.handleQueryRefund(row)
                                },
                                className: 'views-admin-orders-admin-orders-view__action-5',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-b09d4341d': '',
                                    name: 'refresh',
                                    size: 'sm',
                                    className: $.refundQueryingIds.has(row.id)
                                      ? 'views-admin-orders-admin-orders-view__icon'
                                      : '',
                                  })}
                                />
                              }{' '}
                              {ui.text($.t('payment.admin.queryRefundStatus'))}
                            </LiquidButton>
                          ) : $.canDirectRefund(row) ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-b09d4341d': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.openRefundDialog(row)
                                },
                                className: 'views-admin-orders-admin-orders-view__action-6',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-b09d4341d': '', name: 'dollar', size: 'sm' })} />}{' '}
                              {ui.text($.t('payment.admin.refund'))}
                            </LiquidButton>
                          ) : null}
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () =>
                $.orderPagination.total > 0 ? (
                  <Pagination
                    {...ui.props({
                      'data-s-b09d4341d': '',
                      page: $.orderPagination.page,
                      total: $.orderPagination.total,
                      pageSize: $.orderPagination.page_size,
                      onUpdatePage: $.handleOrderPageChange,
                      onUpdatePageSize: $.handleOrderPageSizeChange,
                    })}
                  />
                ) : null,
            },
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-b09d4341d': '',
            show: $.showDetailDialog,
            title: $.t('payment.admin.orderDetail'),
            width: 'wide',
            onClose: () => {
              $.showDetailDialog = false
            },
          })}
        >
          {$.selectedOrder ? (
            <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel">
              {
                <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-7">
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.orders.orderId'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-2"
                        >
                          {'#'}
                          {ui.text($.selectedOrder.id)}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.orders.orderNo'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-3"
                        >
                          {ui.text($.selectedOrder.out_trade_no)}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.orders.status'))}
                        </p>
                      }
                      {
                        <OrderStatusBadge
                          {...ui.props({ 'data-s-b09d4341d': '', status: $.selectedOrder.status })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text(
                            $.t(
                              $.selectedOrder.order_type === 'balance'
                                ? 'payment.orders.creditedPoints'
                                : 'payment.orders.pointsPaid',
                            ),
                          )}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-3"
                        >
                          {ui.text($.formatPoints($.orderPoints($.selectedOrder)))}
                        </p>
                      }
                    </div>
                  }
                  {$.selectedOrder.order_type === 'balance' ? (
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.orders.payAmount'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-3"
                        >
                          {ui.text($.formatCNY($.selectedOrder.pay_amount))}
                        </p>
                      }
                    </div>
                  ) : null}
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.orders.paymentMethod'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-4"
                        >
                          {ui.text(
                            $.t(
                              'payment.methods.' + $.selectedOrder.payment_type,
                              $.selectedOrder.payment_type,
                            ),
                          )}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.admin.feeRate'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-4"
                        >
                          {ui.text($.selectedOrder.fee_rate)}
                          {'%'}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.orders.createdAt'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-4"
                        >
                          {ui.text($.formatDateTime($.selectedOrder.created_at))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.admin.expiresAt'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-4"
                        >
                          {ui.text($.formatDateTime($.selectedOrder.expires_at))}
                        </p>
                      }
                    </div>
                  }
                  {$.selectedOrder.paid_at ? (
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.admin.paidAt'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-4"
                        >
                          {ui.text($.formatDateTime($.selectedOrder.paid_at))}
                        </p>
                      }
                    </div>
                  ) : null}
                  {$.selectedOrder.refund_amount ? (
                    <div data-s-b09d4341d="">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.admin.refundAmount'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-5"
                        >
                          {ui.text($.formatCNY($.selectedOrder.refund_amount))}
                        </p>
                      }
                    </div>
                  ) : null}
                  {$.selectedOrder.refund_reason ? (
                    <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-8">
                      {
                        <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description">
                          {ui.text($.t('payment.admin.refundReason'))}
                        </p>
                      }
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-4"
                        >
                          {ui.text($.selectedOrder.refund_reason)}
                        </p>
                      }
                    </div>
                  ) : null}
                  {$.selectedOrder.refund_requested_at ? (
                    <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-9">
                      {
                        <p
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__description-6"
                        >
                          {ui.text($.t('payment.admin.refundRequestInfo'))}
                        </p>
                      }
                      {
                        <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-7">
                          {
                            <div data-s-b09d4341d="">
                              {
                                <p
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__description"
                                >
                                  {ui.text($.t('payment.admin.refundRequestedAt'))}
                                </p>
                              }
                              {
                                <p
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__description-4"
                                >
                                  {ui.text($.formatDateTime($.selectedOrder.refund_requested_at))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div data-s-b09d4341d="">
                              {
                                <p
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__description"
                                >
                                  {ui.text($.t('payment.admin.refundRequestedBy'))}
                                </p>
                              }
                              {
                                <p
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__description-4"
                                >
                                  {'#'}
                                  {ui.text($.selectedOrder.refund_requested_by)}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div
                              data-s-b09d4341d=""
                              className="views-admin-orders-admin-orders-view__panel-8"
                            >
                              {
                                <p
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__description"
                                >
                                  {ui.text($.t('payment.admin.refundRequestReason'))}
                                </p>
                              }
                              {
                                <p
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__description-4"
                                >
                                  {ui.text($.selectedOrder.refund_request_reason)}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
              {$.orderAuditLogs.length > 0 ? (
                <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-10">
                  {
                    <p data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__description-7">
                      {ui.text($.t('payment.admin.auditLogs'))}
                    </p>
                  }
                  {
                    <div data-s-b09d4341d="" className="views-admin-orders-admin-orders-view__panel-11">
                      {ui.list($.orderAuditLogs, (log) => (
                        <div
                          key={log.id}
                          data-s-b09d4341d=""
                          className="views-admin-orders-admin-orders-view__panel-12"
                        >
                          {
                            <div
                              data-s-b09d4341d=""
                              className="views-admin-orders-admin-orders-view__panel-13"
                            >
                              {
                                <span
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__text-2"
                                >
                                  {ui.text(log.action)}
                                </span>
                              }
                              {
                                <span
                                  data-s-b09d4341d=""
                                  className="views-admin-orders-admin-orders-view__text-3"
                                >
                                  {ui.text($.formatDateTime(log.created_at))}
                                </span>
                              }
                            </div>
                          }
                          {log.detail ? (
                            <div
                              data-s-b09d4341d=""
                              className="views-admin-orders-admin-orders-view__panel-14"
                            >
                              {ui.text(log.detail)}
                            </div>
                          ) : null}
                          {log.operator ? (
                            <div
                              data-s-b09d4341d=""
                              className="views-admin-orders-admin-orders-view__panel-15"
                            >
                              {ui.text($.t('payment.admin.operator'))}
                              {': '}
                              {ui.text(log.operator)}
                            </div>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  }
                </div>
              ) : null}
            </div>
          ) : null}
        </BaseDialog>
      }
      {
        <AdminRefundDialog
          {...ui.props({
            'data-s-b09d4341d': '',
            show: $.showRefundDialog,
            order: $.selectedOrder,
            submitting: $.refundSubmitting,
            onConfirm: $.handleRefund,
            onCancel: $.closeRefundDialog,
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-b09d4341d': '',
            show: !!$.deleteTarget,
            title: $.t('payment.deleteOrder'),
            width: 'narrow',
            onClose: () => {
              $.deleteTarget = null
            },
            slots: {
              footer: () => (
                <div data-s-b09d4341d="" className="order-delete-dialog__actions">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-b09d4341d': '',
                        variant: 'outline',
                        className: 'btn btn-secondary',
                        disabled: $.deleteSubmitting,
                        onClick: () => {
                          $.deleteTarget = null
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-b09d4341d': '',
                        variant: 'destructive',
                        className: 'btn btn-danger',
                        disabled: $.deleteSubmitting,
                        onClick: $.confirmDeleteOrder,
                      })}
                    >
                      {ui.text($.deleteSubmitting ? $.t('common.processing') : $.t('common.delete'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {<p data-s-b09d4341d="">{ui.text($.t('payment.confirmDeleteOrder'))}</p>}
        </BaseDialog>
      }
    </AppLayout>
  )
})
