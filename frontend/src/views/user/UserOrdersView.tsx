import { LiquidButton } from '@/components/liquid'
import { ref, reactive, computed, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import { useAppStore } from '@/stores'
import { paymentAPI } from '@/api/payment'
import { extractI18nErrorMessage } from '@/utils/apiError'
import type { PaymentOrder } from '@/types/payment'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import OrderTable from '@/components/payment/OrderTable'
import './UserOrdersView.css'

import * as ui from '@/ui/view'

export default ui.view('UserOrdersView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const router = useRouter()
  const appStore = useAppStore()

  const loading = ref(true)
  const actionLoading = ref(false)
  const orders = ref<PaymentOrder[]>([])
  const refundCapableProviders = ref<Set<string>>(new Set())
  const currentFilter = ref('')
  const cancelTargetId = ref<string | null>(null)
  const deleteTargetId = ref<string | null>(null)
  const pagination = reactive({ page: 1, page_size: 20, total: 0 })

  const statusFilters = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'PENDING', label: t('payment.status.pending') },
    { value: 'CANCELLED', label: t('payment.status.cancelled') },
    { value: 'COMPLETED', label: t('payment.status.completed') },
    { value: 'FAILED', label: t('payment.status.failed') },
    { value: 'REFUNDED', label: t('payment.status.refunded') },
  ])

  async function fetchOrders() {
    loading.value = true
    try {
      const res = await paymentAPI.getMyOrders({
        page: pagination.page,
        page_size: pagination.page_size,
        status: currentFilter.value || undefined,
      })
      orders.value = res.data.items || []
      pagination.total = res.data.total || 0
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      loading.value = false
    }
  }

  function handlePageChange(page: number) {
    pagination.page = page
    fetchOrders()
  }
  function handlePageSizeChange(size: number) {
    pagination.page_size = size
    pagination.page = 1
    fetchOrders()
  }

  function handleCancel(orderId: string) {
    cancelTargetId.value = orderId
  }

  async function confirmCancel() {
    if (!cancelTargetId.value) return
    actionLoading.value = true
    try {
      await paymentAPI.cancelOrder(cancelTargetId.value)
      appStore.showSuccess(t('common.success'))
      cancelTargetId.value = null
      await fetchOrders()
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      actionLoading.value = false
    }
  }

  async function confirmDelete() {
    if (!deleteTargetId.value) return
    actionLoading.value = true
    try {
      await paymentAPI.deleteOrder(deleteTargetId.value)
      appStore.showSuccess(t('payment.orderDeleted'))
      deleteTargetId.value = null
      if (orders.value.length === 1 && pagination.page > 1) pagination.page -= 1
      await fetchOrders()
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      actionLoading.value = false
    }
  }

  function openRefundTicket(order: PaymentOrder) {
    void router.push({ path: '/tickets', query: { new: 'refund', order_id: order.id } })
  }

  function canRequestRefund(order: PaymentOrder): boolean {
    if (order.order_type !== 'balance') return false
    if (!['COMPLETED', 'PARTIALLY_REFUNDED', 'REFUND_FAILED'].includes(order.status)) return false
    if (!order.provider_instance_id) return false
    return refundCapableProviders.value.has(order.provider_instance_id)
  }

  async function loadRefundEligibility() {
    try {
      const res = await paymentAPI.getRefundEligibleProviders()
      refundCapableProviders.value = new Set(
        res.data.refund_enabled_provider_instance_ids || res.data.provider_instance_ids || [],
      )
    } catch {
      /* ignore — default to hiding refund button */
    }
  }

  onMounted(() => {
    fetchOrders()
    loadRefundEligibility()
  })

  const $ = ui.bindings({
    fetchOrders,
    loading,
    t,
    router,
    statusFilters,
    currentFilter,
    orders,
    handleCancel,
    deleteTargetId,
    openRefundTicket,
    canRequestRefund,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    cancelTargetId,
    actionLoading,
    confirmCancel,
    confirmDelete,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-50e31fe41': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-50e31fe41': '',
                    variant: 'outline',
                    onClick: $.fetchOrders,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-50e31fe41': '',
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-user-user-orders-view__icon' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-50e31fe41': '',
                    className: 'btn btn-primary',
                    onClick: () => {
                      $.router.push('/purchase')
                    },
                  })}
                >
                  {ui.text($.t('payment.result.backToRecharge'))}
                </LiquidButton>
              }
            </>
          ),
        },
      })}
    >
      {
        <TablePageLayout
          {...ui.props({
            'data-s-50e31fe41': '',
            slots: {
              filters: () => (
                <div data-s-50e31fe41="" className="toolbar-surface toolbar-row">
                  {
                    <div data-s-50e31fe41="" className="toolbar-group">
                      {
                        <Select
                          {...ui.props({
                            'data-s-50e31fe41': '',
                            options: $.statusFilters,
                            className: 'views-user-user-orders-view__field',
                            onChange: $.fetchOrders,
                            modelValue: $.currentFilter,
                            onUpdateModelValue: ($next: any) => {
                              $.currentFilter = $next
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
                    'data-s-50e31fe41': '',
                    orders: $.orders,
                    loading: $.loading,
                    slots: {
                      actions: ({ row }: any) => (
                        <div data-s-50e31fe41="" className="views-user-user-orders-view__panel-5">
                          {row.status === 'PENDING' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-50e31fe41': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleCancel(row.id)
                                },
                                className: 'views-user-user-orders-view__action',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-50e31fe41': '', name: 'x', size: 'sm' })} />}
                              {<span data-s-50e31fe41="">{ui.text($.t('payment.orders.cancel'))}</span>}
                            </LiquidButton>
                          ) : null}
                          {row.status === 'CANCELLED' ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-50e31fe41': '',
                                variant: 'destructive',
                                className: 'btn btn-danger btn-xs',
                                onClick: () => {
                                  $.deleteTargetId = row.id
                                },
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-50e31fe41': '', name: 'trash', size: 'sm' })} />}
                              {<span data-s-50e31fe41="">{ui.text($.t('common.delete'))}</span>}
                            </LiquidButton>
                          ) : null}
                          {$.canRequestRefund(row) ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-50e31fe41': '',
                                variant: 'ghost',
                                onClick: () => {
                                  $.openRefundTicket(row)
                                },
                                className: 'views-user-user-orders-view__action-2',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-50e31fe41': '', name: 'dollar', size: 'sm' })} />}
                              {
                                <span data-s-50e31fe41="">
                                  {ui.text($.t('payment.orders.requestRefund'))}
                                </span>
                              }
                            </LiquidButton>
                          ) : null}
                        </div>
                      ),
                    },
                  })}
                />
              ),
              pagination: () =>
                $.pagination.total > 0 ? (
                  <Pagination
                    {...ui.props({
                      'data-s-50e31fe41': '',
                      page: $.pagination.page,
                      total: $.pagination.total,
                      pageSize: $.pagination.page_size,
                      onUpdatePage: $.handlePageChange,
                      onUpdatePageSize: $.handlePageSizeChange,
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
            'data-s-50e31fe41': '',
            show: !!$.cancelTargetId,
            title: $.t('payment.orders.cancel'),
            width: 'narrow',
            onClose: () => {
              $.cancelTargetId = null
            },
            slots: {
              footer: () => (
                <div data-s-50e31fe41="" className="views-user-user-orders-view__panel-6">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-50e31fe41': '',
                        variant: 'outline',
                        className: 'btn btn-secondary',
                        onClick: () => {
                          $.cancelTargetId = null
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-50e31fe41': '',
                        variant: 'destructive',
                        className: 'btn btn-danger',
                        disabled: $.actionLoading,
                        onClick: $.confirmCancel,
                      })}
                    >
                      {ui.text($.actionLoading ? $.t('common.processing') : $.t('payment.orders.cancel'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <p data-s-50e31fe41="" className="views-user-user-orders-view__description">
              {ui.text($.t('payment.confirmCancel'))}
            </p>
          }
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-50e31fe41': '',
            show: !!$.deleteTargetId,
            title: $.t('payment.deleteOrder'),
            width: 'narrow',
            onClose: () => {
              $.deleteTargetId = null
            },
            slots: {
              footer: () => (
                <div data-s-50e31fe41="" className="views-user-user-orders-view__panel-6">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-50e31fe41': '',
                        variant: 'outline',
                        className: 'btn btn-secondary',
                        disabled: $.actionLoading,
                        onClick: () => {
                          $.deleteTargetId = null
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-50e31fe41': '',
                        variant: 'destructive',
                        className: 'btn btn-danger',
                        disabled: $.actionLoading,
                        onClick: $.confirmDelete,
                      })}
                    >
                      {ui.text($.actionLoading ? $.t('common.processing') : $.t('common.delete'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <p data-s-50e31fe41="" className="views-user-user-orders-view__description">
              {ui.text($.t('payment.confirmDeleteOrder'))}
            </p>
          }
        </BaseDialog>
      }
    </AppLayout>
  )
})
