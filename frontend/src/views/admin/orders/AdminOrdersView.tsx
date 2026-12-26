import { usePageRequest } from '@/composables/usePageRequest'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { useOrderColumns } from '@/components/payment/useOrderColumns'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { LiquidButton, LiquidSelect } from '@/components/liquid'
import { ref, reactive, computed, onBeforeUnmount, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import { useAppStore } from '@/stores/app'
import { adminPaymentAPI } from '@/api/admin/payment'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { canDirectRefund, formatOrderDateTime } from '@/components/payment/orderUtils'
import type { PaymentOrder } from '@/types/payment'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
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

function OrderAction({ label, icon, busy, onClick }: {
  label: string
  icon: React.ComponentProps<typeof Icon>['name']
  busy?: boolean
  onClick: () => void
}) {
  return (
    <Tooltip>
      <TooltipTrigger render={
        <LiquidButton variant="ghost" size="icon-sm" aria-label={label}
          className={icon === 'trash' ? 'text-destructive' : undefined}
          disabled={busy} aria-busy={busy} onClick={onClick} />
      }>
        <Icon name={icon} size="sm" className={busy ? 'animate-spin' : ''} />
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}

export default ui.view('AdminOrdersView', [], [], [], (_ctx) => {
  interface AuditLog {
    id: string
    action: string
    detail: string | null
    operator: string | null
    created_at: string
  }

  const { t } = useI18n()
  const columnSettings = useOrderColumns(true)
  const router = useRouter()
  const appStore = useAppStore()

  const ordersLoading = ref(true)
  const orders = ref<PaymentOrder[]>([])
  const orderSearch = ref('')
  const orderFilters = reactive({ status: '', payment_type: '', order_type: '' })
  const sizes = getPageSizePreferences(100)
  const orderPagination = reactive({ page: 1, page_size: sizes.pageSize, total: 0 })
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
  onBeforeUnmount(() => { if (debounceTimer) clearTimeout(debounceTimer) })
  function debounceLoadOrders() {
    request.cancel()
    if (debounceTimer) clearTimeout(debounceTimer)
    debounceTimer = setTimeout(() => handleOrderPageChange(1), 300)
  }

  const request = usePageRequest(ordersLoading)
  function loadOrders() {
    if (debounceTimer) clearTimeout(debounceTimer)
    const params = {
      page_size: orderPagination.page_size,
      keyword: orderSearch.value || undefined,
      status: orderFilters.status || undefined,
      payment_type: orderFilters.payment_type || undefined,
      order_type: orderFilters.order_type || undefined,
    }
    return request.load(orderPagination.page,
      async page => (await adminPaymentAPI.getOrders({ ...params, page })).data,
      data => {
        orders.value = data.items
        orderPagination.page = data.page
        orderPagination.page_size = data.page_size
        orderPagination.total = data.total
      },
      error => {
        orders.value = []
        orderPagination.page = 1
        orderPagination.total = 0
        appStore.showError(extractI18nErrorMessage(error, t, 'payment.errors', t('common.error')))
      },
    )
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
    <AppLayout data-s-b09d4341d="">
      {
        <AdminPageLayout
          {...ui.props({
            'data-s-b09d4341d': '',
            slots: {
              actions: () => (
                <>
                  {columnSettings.picker()}
                  <LiquidButton variant="outline" size="icon-sm" disabled={$.ordersLoading} onClick={$.loadOrders}
                    aria-label={$.t('common.refresh')} title={$.t('common.refresh')}>
                    <Icon name="refresh" size="sm" className={$.ordersLoading ? 'animate-spin' : ''} />
                  </LiquidButton>
                </>
              ),
              filters: () => (
                <div className="flex w-full min-w-0 flex-wrap items-center gap-2">
                  <InputGroup className="w-full md:w-auto md:min-w-52 md:flex-1">
                    <InputGroupAddon align="inline-start">
                      <Icon name="search" size="sm" />
                    </InputGroupAddon>
                    <InputGroupInput
                      type="text"
                      aria-label={$.t('payment.admin.searchOrders')}
                      placeholder={$.t('payment.admin.searchOrders')}
                      value={$.orderSearch}
                      onChange={(event) => {
                        $.orderSearch = event.currentTarget.value
                        $.debounceLoadOrders()
                      }}
                    />
                  </InputGroup>
                  <div className="min-w-0 flex-[1_1_9rem] md:max-w-52">
                    <Select
                      ariaLabel={$.t('payment.admin.allStatuses')}
                      options={$.statusFilterOptions}
                      modelValue={$.orderFilters.status}
                      onUpdateModelValue={(value: string) => { $.orderFilters.status = value }}
                      onChange={() => $.handleOrderPageChange(1)}
                    />
                  </div>
                  <LiquidSelect
                    className="min-w-0 flex-[1_1_9rem] md:max-w-52"
                    label={$.t('payment.admin.allPaymentTypes')}
                    options={$.paymentTypeFilterOptions}
                    value={$.orderFilters.payment_type}
                    onChange={(value) => {
                      $.orderFilters.payment_type = value
                      $.handleOrderPageChange(1)
                    }}
                  />
                  <LiquidSelect
                    className="min-w-0 flex-[1_1_9rem] md:max-w-52"
                    label={$.t('payment.admin.allOrderTypes')}
                    options={$.orderTypeFilterOptions}
                    value={$.orderFilters.order_type}
                    onChange={(value) => {
                      $.orderFilters.order_type = value
                      $.handleOrderPageChange(1)
                    }}
                  />
                </div>
              ),
              default: () => (
                <OrderTable
                  {...ui.props({
                    'data-s-b09d4341d': '',
                    columns: columnSettings.columns.value,
                    orders: $.orders,
                    loading: $.ordersLoading,
                    showUser: true,
                    slots: {
                      actions: ({ row }: { row: PaymentOrder }) => (
                        <div className="inline-flex items-center gap-1">
                          <OrderAction label={$.t('common.view')} icon="eye" onClick={() => $.showOrderDetail(row)} />
                          {row.status === 'PENDING' ? (
                            <OrderAction label={$.t('payment.orders.cancel')} icon="x" onClick={() => $.handleCancelOrder(row)} />
                          ) : null}
                          {row.status === 'FAILED' ? (
                            <OrderAction label={$.t('payment.admin.retry')} icon="refresh" onClick={() => $.handleRetryOrder(row)} />
                          ) : null}
                          {row.status === 'CANCELLED' ? (
                            <OrderAction label={$.t('common.delete')} icon="trash" onClick={() => { $.deleteTarget = row }} />
                          ) : null}
                          {row.status === 'REFUND_REQUESTED' && $.canDirectRefund(row) ? (
                            <>
                              {row.refund_amount ? (
                                <span className="text-sm font-medium tabular-nums">{$.formatCNY(row.refund_amount)}</span>
                              ) : null}
                              <OrderAction label={$.t('payment.admin.approveRefund')} icon="check" onClick={() => $.openRefundDialog(row)} />
                            </>
                          ) : row.status === 'REFUND_FAILED' && $.canDirectRefund(row) ? (
                            <OrderAction label={$.t('payment.admin.retryRefund')} icon="refresh" onClick={() => $.openRefundDialog(row)} />
                          ) : row.status === 'REFUND_PENDING' ? (
                            <OrderAction label={$.t('payment.admin.queryRefundStatus')} icon="refresh"
                              busy={$.refundQueryingIds.has(row.id)} onClick={() => $.handleQueryRefund(row)} />
                          ) : $.canDirectRefund(row) ? (
                            <OrderAction label={$.t('payment.admin.refund')} icon="dollar" onClick={() => $.openRefundDialog(row)} />
                          ) : null}
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () => (
                <Pagination
                  {...ui.props({
                    'data-s-b09d4341d': '',
                    page: $.orderPagination.page,
                    total: $.orderPagination.total,
                    pageSize: $.orderPagination.page_size,
                    pageSizeOptions: sizes.pageSizes,
                    onUpdatePage: $.handleOrderPageChange,
                    onUpdatePageSize: $.handleOrderPageSizeChange,
                  })}
                />
              ),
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
                        className: '',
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
                        className: '',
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
