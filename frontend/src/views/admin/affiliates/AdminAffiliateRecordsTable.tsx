import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { computed, defineComponent, h, onMounted, reactive, ref, type PropType } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import OrderStatusBadge from '@/components/payment/OrderStatusBadge'
import type { Column } from '@/components/common/types'
import { useAppStore } from '@/stores/app'
import {
  affiliatesAPI,
  type AffiliateInviteRecord,
  type AffiliateRebateRecord,
  type AffiliateTransferRecord,
  type AffiliateUserOverview,
  type ListAffiliateRecordsParams,
} from '@/api/admin/affiliates'
import type { PaginatedResponse } from '@/types'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { formatCNY, formatDateTime as formatDisplayDateTime, formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('AdminAffiliateRecordsTable', ['type'], ['onOpen'], [], (ctx) => {
  type RecordType = 'invites' | 'rebates' | 'transfers'
  type AffiliateRecord = AffiliateInviteRecord | AffiliateRebateRecord | AffiliateTransferRecord

  const props = ctx.inputs<{
    type: RecordType
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()
  const loading = ref(true)
  const records = ref<AffiliateRecord[]>([])
  const filters = reactive({ search: '', start_at: '', end_at: '' })
  const pagination = reactive({ page: 1, page_size: 20, total: 0 })
  const overviewDialog = ref(false)
  const overviewLoading = ref(false)
  const selectedOverview = ref<AffiliateUserOverview | null>(null)
  let debounceTimer: ReturnType<typeof setTimeout> | null = null

  const columns = computed<Column[]>(() => {
    if (props.type === 'invites') {
      return [
        { key: 'inviter', label: t('admin.affiliates.records.inviter'), sortable: true },
        { key: 'invitee', label: t('admin.affiliates.records.invitee'), sortable: true },
        { key: 'aff_code', label: t('admin.affiliates.records.affCode'), sortable: true },
        { key: 'total_rebate', label: t('admin.affiliates.records.totalRebate'), sortable: true },
        { key: 'created_at', label: t('admin.affiliates.records.invitedAt'), sortable: true },
      ]
    }
    if (props.type === 'rebates') {
      return [
        { key: 'order', label: t('admin.affiliates.records.order'), sortable: true },
        { key: 'inviter', label: t('admin.affiliates.records.inviter'), sortable: true },
        { key: 'invitee', label: t('admin.affiliates.records.invitee'), sortable: true },
        { key: 'recipient', label: t('admin.affiliates.records.recipient'), sortable: true },
        { key: 'order_amount', label: t('admin.affiliates.records.orderAmount'), sortable: true },
        { key: 'pay_amount', label: t('admin.affiliates.records.payAmount'), sortable: true },
        { key: 'rebate_amount', label: t('admin.affiliates.records.rebateAmount') },
        { key: 'reversed_points', label: t('admin.affiliates.records.reversedPoints') },
        { key: 'net_rebate_points', label: t('admin.affiliates.records.netRebatePoints') },
        { key: 'payment_type', label: t('admin.affiliates.records.paymentType'), sortable: true },
        { key: 'order_status', label: t('admin.affiliates.records.orderStatus'), sortable: true },
        { key: 'created_at', label: t('admin.affiliates.records.rebatedAt'), sortable: true },
      ]
    }
    return [
      { key: 'user', label: t('admin.affiliates.records.user'), sortable: true },
      { key: 'amount', label: t('admin.affiliates.records.transferAmount'), sortable: true },
      { key: 'balance_after', label: t('admin.affiliates.records.balanceAfter'), sortable: true },
      {
        key: 'available_quota_after',
        label: t('admin.affiliates.records.availableQuotaAfter'),
        sortable: true,
      },
      { key: 'frozen_quota_after', label: t('admin.affiliates.records.frozenQuotaAfter'), sortable: true },
      { key: 'history_quota_after', label: t('admin.affiliates.records.historyQuotaAfter'), sortable: true },
      { key: 'created_at', label: t('admin.affiliates.records.transferredAt'), sortable: true },
    ]
  })

  const sortStorageKey = computed(() => `admin-affiliate-${props.type}-table-sort`)

  function loadInitialSortState(): { sort_by: string; sort_order: 'asc' | 'desc' } {
    const fallback = { sort_by: 'created_at', sort_order: 'desc' as 'asc' | 'desc' }
    try {
      const raw = localStorage.getItem(sortStorageKey.value)
      if (!raw) return fallback
      const parsed = JSON.parse(raw) as { key?: string; order?: string }
      const key = typeof parsed.key === 'string' ? parsed.key : ''
      if (!columns.value.some((column) => column.key === key && column.sortable)) return fallback
      return {
        sort_by: key,
        sort_order: parsed.order === 'asc' ? 'asc' : 'desc',
      }
    } catch {
      return fallback
    }
  }

  const sortState = reactive(loadInitialSortState())

  function userTimezone(): string {
    try {
      return Intl.DateTimeFormat().resolvedOptions().timeZone
    } catch {
      return 'UTC'
    }
  }

  function buildParams(): ListAffiliateRecordsParams {
    return {
      page: pagination.page,
      page_size: pagination.page_size,
      search: filters.search.trim() || undefined,
      start_at: filters.start_at || undefined,
      end_at: filters.end_at || undefined,
      sort_by: sortState.sort_by,
      sort_order: sortState.sort_order,
      timezone: userTimezone(),
    }
  }

  async function fetchRecords(
    params: ListAffiliateRecordsParams,
  ): Promise<PaginatedResponse<AffiliateRecord>> {
    if (props.type === 'invites') {
      return affiliatesAPI.listInviteRecords(params)
    }
    if (props.type === 'rebates') {
      return affiliatesAPI.listRebateRecords(params)
    }
    return affiliatesAPI.listTransferRecords(params)
  }

  async function loadRecords() {
    loading.value = true
    try {
      const res = await fetchRecords(buildParams())
      records.value = res.items || []
      pagination.total = res.total || 0
    } catch (error) {
      appStore.showError(extractI18nErrorMessage(error, t, 'admin.affiliates.errors', t('common.error')))
    } finally {
      loading.value = false
    }
  }

  function debounceLoad() {
    if (debounceTimer) clearTimeout(debounceTimer)
    debounceTimer = setTimeout(() => reloadFromFirstPage(), 300)
  }

  function reloadFromFirstPage() {
    pagination.page = 1
    void loadRecords()
  }

  function handlePageChange(page: number) {
    pagination.page = page
    void loadRecords()
  }

  function handlePageSizeChange(size: number) {
    pagination.page_size = size
    pagination.page = 1
    void loadRecords()
  }

  function handleSort(key: string, order: 'asc' | 'desc') {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    void loadRecords()
  }

  function formatPercent(value: number | null | undefined): string {
    const rounded = Math.round(Number(value || 0) * 100) / 100
    return `${Number.isInteger(rounded) ? rounded.toString() : rounded.toString()}%`
  }

  function formatDateTime(value: string | null | undefined): string {
    return value ? formatDisplayDateTime(value) : '-'
  }

  async function openUserOverview(userId: string) {
    if (!userId) return
    overviewDialog.value = true
    overviewLoading.value = true
    selectedOverview.value = null
    try {
      selectedOverview.value = await affiliatesAPI.getUserOverview(userId)
    } catch (error) {
      overviewDialog.value = false
      appStore.showError(extractI18nErrorMessage(error, t, 'admin.affiliates.errors', t('common.error')))
    } finally {
      overviewLoading.value = false
    }
  }

  const UserCell = defineComponent({
    props: {
      id: { type: String, required: true },
      email: { type: String, default: '' },
      username: { type: String, default: '' },
      clickable: { type: Boolean, default: false },
    },
    emits: ['open'],
    setup(cellProps, { emit }) {
      return () =>
        h('div', { class: 'views-admin-affiliates-admin-affiliate-records-table__panel-3' }, [
          h(
            'div',
            { class: 'views-admin-affiliates-admin-affiliate-records-table__panel-4' },
            `#${cellProps.id}`,
          ),
          h(
            cellProps.clickable ? 'button' : 'div',
            {
              class: cellProps.clickable
                ? 'views-admin-affiliates-admin-affiliate-records-table__state'
                : 'views-admin-affiliates-admin-affiliate-records-table__state-2',
              type: cellProps.clickable ? 'button' : undefined,
              onClick: cellProps.clickable ? () => emit('open', cellProps.id) : undefined,
            },
            cellProps.email || '-',
          ),
          h(
            'div',
            { class: 'views-admin-affiliates-admin-affiliate-records-table__panel-5' },
            cellProps.username || '-',
          ),
        ])
    },
  })

  const AmountText = defineComponent({
    props: {
      value: { type: Number, default: 0 },
      strong: { type: Boolean, default: false },
    },
    setup(amountProps) {
      return () =>
        h(
          'span',
          {
            class: amountProps.strong
              ? 'views-admin-affiliates-admin-affiliate-records-table__state-3'
              : 'views-admin-affiliates-admin-affiliate-records-table__text-2',
          },
          formatPoints(amountProps.value),
        )
    },
  })

  const NullableAmountText = defineComponent({
    props: {
      value: { type: Number as PropType<number | null | undefined>, default: null },
    },
    setup(amountProps) {
      return () => {
        const value = amountProps.value
        if (value === null || value === undefined) {
          return h('span', { class: 'views-admin-affiliates-admin-affiliate-records-table__render' }, '-')
        }
        return h(AmountText, { value })
      }
    },
  })

  const OverviewStat = defineComponent({
    props: {
      label: { type: String, required: true },
      value: { type: String, required: true },
      mono: { type: Boolean, default: false },
    },
    setup(statProps) {
      return () =>
        h('div', { class: 'views-admin-affiliates-admin-affiliate-records-table__render-2' }, [
          h(
            'div',
            { class: 'views-admin-affiliates-admin-affiliate-records-table__render-3' },
            statProps.label,
          ),
          h(
            'div',
            {
              class: statProps.mono
                ? 'views-admin-affiliates-admin-affiliate-records-table__state-4'
                : 'views-admin-affiliates-admin-affiliate-records-table__state-5',
            },
            statProps.value,
          ),
        ])
    },
  })

  onMounted(() => {
    void loadRecords()
  })

  const $ = ui.bindings({
    loading,
    t,
    loadRecords,
    debounceLoad,
    filters,
    reloadFromFirstPage,
    columns,
    records,
    sortStorageKey,
    handleSort,
    props,
    openUserOverview,
    formatCNY,
    formatPoints,
    formatDateTime,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    overviewDialog,
    overviewLoading,
    selectedOverview,
    formatPercent,
  })
  return () => (
    <AppLayout
      {...ui.props({
        slots: {
          'header-actions': () => (
            <LiquidButton
              {...ui.props({
                variant: 'outline',
                className: 'views-admin-affiliates-admin-affiliate-records-table__action btn btn-secondary',
                disabled: $.loading,
                title: $.t('common.refresh'),
                onClick: $.loadRecords,
              })}
            >
              {
                <Icon
                  {...ui.props({
                    name: 'refresh',
                    size: 'md',
                    className: $.loading
                      ? 'views-admin-affiliates-admin-affiliate-records-table__icon-2'
                      : '',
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
            slots: {
              filters: () => (
                <div className="toolbar-surface toolbar-row">
                  {
                    <div className="toolbar-group toolbar-group--grow">
                      {
                        <div className="views-admin-affiliates-admin-affiliate-records-table__panel-2">
                          {
                            <Icon
                              {...ui.props({
                                name: 'search',
                                size: 'md',
                                className: 'views-admin-affiliates-admin-affiliate-records-table__icon',
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'text',
                                  className:
                                    'views-admin-affiliates-admin-affiliate-records-table__field input',
                                  placeholder: $.t('admin.affiliates.records.searchPlaceholder'),
                                  onInput: $.debounceLoad,
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.filters.search,
                                  ($next: any) => {
                                    $.filters.search = $next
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
                        <DateTimePicker
                          {...ui.props({
                            type: 'date',
                            className: 'views-admin-affiliates-admin-affiliate-records-table__field-2 input',
                            title: $.t('admin.affiliates.records.startAt'),
                            onChange: $.reloadFromFirstPage,
                            modelValue: $.filters.start_at,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.start_at = $next
                            },
                          })}
                        />
                      }
                      {
                        <DateTimePicker
                          {...ui.props({
                            type: 'date',
                            className: 'views-admin-affiliates-admin-affiliate-records-table__field-2 input',
                            title: $.t('admin.affiliates.records.endAt'),
                            onChange: $.reloadFromFirstPage,
                            modelValue: $.filters.end_at,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.end_at = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              ),
              table: () => (
                <DataTable
                  {...ui.props({
                    columns: $.columns,
                    data: $.records,
                    loading: $.loading,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    sortStorageKey: $.sortStorageKey,
                    onSort: $.handleSort,
                    slots: {
                      'cell-inviter': ({ row }: any) => (
                        <UserCell
                          {...ui.props({
                            id: row.inviter_id,
                            email: row.inviter_email,
                            username: row.inviter_username,
                            clickable: $.props.type !== 'transfers',
                            onOpen: $.openUserOverview,
                          })}
                        />
                      ),
                      'cell-invitee': ({ row }: any) => (
                        <UserCell
                          {...ui.props({
                            id: row.invitee_id,
                            email: row.invitee_email,
                            username: row.invitee_username,
                            clickable: $.props.type !== 'transfers',
                            onOpen: $.openUserOverview,
                          })}
                        />
                      ),
                      'cell-recipient': ({ row }: any) => (
                        <UserCell
                          {...ui.props({
                            id: row.recipient_id,
                            email: row.recipient_email,
                            username: row.recipient_username,
                            clickable: true,
                            onOpen: $.openUserOverview,
                          })}
                        />
                      ),
                      'cell-user': ({ row }: any) => (
                        <UserCell
                          {...ui.props({
                            id: row.user_id,
                            email: row.user_email,
                            username: row.username,
                            clickable: true,
                            onOpen: $.openUserOverview,
                          })}
                        />
                      ),
                      'cell-aff_code': ({ row }: any) => (
                        <span className="views-admin-affiliates-admin-affiliate-records-table__text">
                          {ui.text(row.aff_code || '-')}
                        </span>
                      ),
                      'cell-order': ({ row }: any) => (
                        <div className="views-admin-affiliates-admin-affiliate-records-table__panel-3">
                          {
                            <div className="views-admin-affiliates-admin-affiliate-records-table__panel-4">
                              {'#'}
                              {ui.text(row.order_id)}
                            </div>
                          }
                          {
                            <div className="views-admin-affiliates-admin-affiliate-records-table__panel-5">
                              {ui.text(row.out_trade_no)}
                            </div>
                          }
                        </div>
                      ),
                      'cell-payment_type': ({ row }: any) =>
                        ui.text($.t('payment.methods.' + row.payment_type, row.payment_type || '-')),
                      'cell-order_status': ({ row }: any) => (
                        <OrderStatusBadge {...ui.props({ status: row.order_status })} />
                      ),
                      'cell-total_rebate': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.total_rebate })} />
                      ),
                      'cell-order_amount': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.order_amount })} />
                      ),
                      'cell-pay_amount': ({ row }: any) => (
                        <span className="views-admin-affiliates-admin-affiliate-records-table__text-2">
                          {ui.text($.formatCNY(row.pay_amount))}
                        </span>
                      ),
                      'cell-rebate_amount': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.rebate_amount, strong: true })} />
                      ),
                      'cell-reversed_points': ({ row }: any) => (
                        <div className="views-admin-affiliates-admin-affiliate-records-table__panel-3">
                          {<AmountText {...ui.props({ value: row.reversed_points })} />}
                          {row.reserved_reversal_points > 0 ? (
                            <span className="views-admin-affiliates-admin-affiliate-records-table__text-3">
                              {ui.text(
                                $.t('admin.affiliates.records.reservedReversalPoints', {
                                  amount: $.formatPoints(row.reserved_reversal_points),
                                }),
                              )}
                            </span>
                          ) : null}
                        </div>
                      ),
                      'cell-net_rebate_points': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.net_rebate_points, strong: true })} />
                      ),
                      'cell-amount': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.amount, strong: true })} />
                      ),
                      'cell-balance_after': ({ row }: any) => (
                        <NullableAmountText {...ui.props({ value: row.balance_after })} />
                      ),
                      'cell-available_quota_after': ({ row }: any) => (
                        <NullableAmountText {...ui.props({ value: row.available_quota_after })} />
                      ),
                      'cell-frozen_quota_after': ({ row }: any) => (
                        <NullableAmountText {...ui.props({ value: row.frozen_quota_after })} />
                      ),
                      'cell-history_quota_after': ({ row }: any) => (
                        <NullableAmountText {...ui.props({ value: row.history_quota_after })} />
                      ),
                      'cell-created_at': ({ row }: any) => (
                        <span className="views-admin-affiliates-admin-affiliate-records-table__text-3">
                          {ui.text($.formatDateTime(row.created_at))}
                        </span>
                      ),
                    },
                  })}
                />
              ),
              pagination: () =>
                $.pagination.total > 0 ? (
                  <Pagination
                    {...ui.props({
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
            show: $.overviewDialog,
            title: $.t('admin.affiliates.overview.title'),
            width: 'normal',
            onClose: () => {
              $.overviewDialog = false
            },
          })}
        >
          {$.overviewLoading ? (
            <div className="views-admin-affiliates-admin-affiliate-records-table__panel-6">
              {<div className="views-admin-affiliates-admin-affiliate-records-table__panel-7" />}
            </div>
          ) : $.selectedOverview ? (
            <div className="views-admin-affiliates-admin-affiliate-records-table__panel-8">
              {
                <div className="views-admin-affiliates-admin-affiliate-records-table__panel-9">
                  {
                    <div className="views-admin-affiliates-admin-affiliate-records-table__panel-4">
                      {'#'}
                      {ui.text($.selectedOverview.user_id)}
                    </div>
                  }
                  {
                    <div className="views-admin-affiliates-admin-affiliate-records-table__panel-10">
                      {ui.text($.selectedOverview.email || '-')}
                    </div>
                  }
                  {
                    <div className="views-admin-affiliates-admin-affiliate-records-table__panel-11">
                      {ui.text($.selectedOverview.username || '-')}
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-affiliates-admin-affiliate-records-table__panel-12">
                  {
                    <OverviewStat
                      {...ui.props({
                        label: $.t('admin.affiliates.overview.affCode'),
                        value: $.selectedOverview.aff_code || '-',
                        mono: true,
                      })}
                    />
                  }
                  {
                    <OverviewStat
                      {...ui.props({
                        label: $.t('admin.affiliates.overview.rebateRate'),
                        value: $.formatPercent($.selectedOverview.rebate_rate_percent),
                      })}
                    />
                  }
                  {
                    <OverviewStat
                      {...ui.props({
                        label: $.t('admin.affiliates.overview.invitedCount'),
                        value: String($.selectedOverview.invited_count),
                      })}
                    />
                  }
                  {
                    <OverviewStat
                      {...ui.props({
                        label: $.t('admin.affiliates.overview.rebatedInviteeCount'),
                        value: String($.selectedOverview.rebated_invitee_count),
                      })}
                    />
                  }
                  {
                    <OverviewStat
                      {...ui.props({
                        label: $.t('admin.affiliates.overview.availableQuota'),
                        value: $.formatPoints($.selectedOverview.available_quota),
                      })}
                    />
                  }
                  {
                    <OverviewStat
                      {...ui.props({
                        label: $.t('admin.affiliates.overview.historyQuota'),
                        value: $.formatPoints($.selectedOverview.history_quota),
                      })}
                    />
                  }
                </div>
              }
            </div>
          ) : null}
        </BaseDialog>
      }
    </AppLayout>
  )
})
