import { usePageRequest } from '@/composables/usePageRequest'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { useOrderColumns } from '@/components/payment/useOrderColumns'
import { LiquidButton, buttonVariants } from '@/components/liquid'
import { ref, reactive, computed, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { RouterLink, useRouter } from '@/router/navigation'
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

import * as ui from '@/ui/view'

export default ui.view('UserOrdersView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const columnSettings = useOrderColumns(false)
  const router = useRouter()
  const appStore = useAppStore()

  const loading = ref(true)
  const actionLoading = ref(false)
  const orders = ref<PaymentOrder[]>([])
  const refundCapableProviders = ref<Set<string>>(new Set())
  const currentFilter = ref('')
  const cancelTargetId = ref<string | null>(null)
  const deleteTargetId = ref<string | null>(null)
  const sizes = getPageSizePreferences(100)
  const pagination = reactive({ page: 1, page_size: sizes.pageSize, total: 0 })

  const statusFilters = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'PENDING', label: t('payment.status.pending') },
    { value: 'CANCELLED', label: t('payment.status.cancelled') },
    { value: 'COMPLETED', label: t('payment.status.completed') },
    { value: 'FAILED', label: t('payment.status.failed') },
    { value: 'REFUNDED', label: t('payment.status.refunded') },
  ])

  const request = usePageRequest(loading)
  function fetchOrders() {
    const params = {
      page_size: pagination.page_size,
      status: currentFilter.value || undefined,
    }
    return request.load(pagination.page,
      async page => (await paymentAPI.getMyOrders({ ...params, page })).data,
      data => {
        orders.value = data.items
        pagination.page = data.page
        pagination.page_size = data.page_size
        pagination.total = data.total
      },
      error => {
        orders.value = []
        pagination.page = 1
        pagination.total = 0
        appStore.showError(extractI18nErrorMessage(error, t, 'payment.errors', t('common.error')))
      },
    )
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

  const refundEnabled = computed(() => {
    const settings = appStore.cachedPublicSettings
    return settings?.payment_enabled === true && settings.support_ticket_refund_enabled !== false
  })

  function canRequestRefund(order: PaymentOrder): boolean {
    if (!refundEnabled.value) return false
    if (order.order_type !== 'balance') return false
    if (!['COMPLETED', 'PARTIALLY_REFUNDED', 'REFUND_FAILED'].includes(order.status)) return false
    if (!order.provider_instance_id) return false
    return refundCapableProviders.value.has(order.provider_instance_id)
  }

  async function loadRefundEligibility() {
    try {
      await appStore.fetchPublicSettings()
      if (!refundEnabled.value) return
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
    <AppLayout>
      {
        <TablePageLayout
          {...ui.props({
            slots: {
              actions: () => (
                <>
                  {columnSettings.picker()}
                  <LiquidButton size="icon" variant="outline" onClick={$.fetchOrders} disabled={$.loading}
                    aria-label={$.t('common.refresh')} title={$.t('common.refresh')}>
                    <Icon name="refresh" size="md" className={$.loading ? 'animate-spin' : ''} />
                  </LiquidButton>
                  <RouterLink to="/purchase" className={buttonVariants({ variant: 'default' })}>
                    {$.t('payment.result.backToRecharge')}
                  </RouterLink>
                </>
              ),
              filters: () => (
                <div className="w-full sm:w-40">
                  <Select options={$.statusFilters} modelValue={$.currentFilter}
                    onUpdateModelValue={(status: string) => { $.currentFilter = status }}
                    onChange={() => $.handlePageChange(1)} />
                </div>
              ),
              table: () => (
                <OrderTable
                  {...ui.props({
                    columns: columnSettings.columns.value,
                    orders: $.orders,
                    loading: $.loading,
                    slots: {
                      actions: ({ row }: { row: PaymentOrder }) => (
                        <div className="flex flex-wrap items-center gap-1">
                          {row.status === 'PENDING' ? (
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.handleCancel(row.id)
                                },
                                size: 'sm',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-50e31fe41': '', name: 'x', size: 'sm' })} />}
                              {<span>{ui.text($.t('payment.orders.cancel'))}</span>}
                            </LiquidButton>
                          ) : null}
                          {row.status === 'CANCELLED' ? (
                            <LiquidButton
                              {...ui.props({
                                variant: 'destructive',
                                size: 'xs',
                                onClick: () => {
                                  $.deleteTargetId = row.id
                                },
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-50e31fe41': '', name: 'trash', size: 'sm' })} />}
                              {<span>{ui.text($.t('common.delete'))}</span>}
                            </LiquidButton>
                          ) : null}
                          {$.canRequestRefund(row) ? (
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                onClick: () => {
                                  $.openRefundTicket(row)
                                },
                                size: 'sm',
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-50e31fe41': '', name: 'dollar', size: 'sm' })} />}
                              {
                                <span>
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
              pagination: () => (
                <Pagination
                  {...ui.props({
                    page: $.pagination.page,
                    total: $.pagination.total,
                    pageSize: $.pagination.page_size,
                    pageSizeOptions: sizes.pageSizes,
                    onUpdatePage: $.handlePageChange,
                    onUpdatePageSize: $.handlePageSizeChange,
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
            show: !!$.cancelTargetId,
            title: $.t('payment.orders.cancel'),
            width: 'narrow',
            onClose: () => {
              $.cancelTargetId = null
            },
            slots: {
              footer: () => (
                <div className="flex flex-wrap justify-end gap-2">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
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
                        variant: 'destructive',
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
            <p className="text-sm">
              {ui.text($.t('payment.confirmCancel'))}
            </p>
          }
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            show: !!$.deleteTargetId,
            title: $.t('payment.deleteOrder'),
            width: 'narrow',
            onClose: () => {
              $.deleteTargetId = null
            },
            slots: {
              footer: () => (
                <div className="flex flex-wrap justify-end gap-2">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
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
                        variant: 'destructive',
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
            <p className="text-sm">
              {ui.text($.t('payment.confirmDeleteOrder'))}
            </p>
          }
        </BaseDialog>
      }
    </AppLayout>
  )
})
