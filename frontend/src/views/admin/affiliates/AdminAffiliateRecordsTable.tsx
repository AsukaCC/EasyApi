import { usePageRequest } from '@/composables/usePageRequest'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { useListColumns } from '@/composables/useListColumns'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { computed, defineComponent, h, onBeforeUnmount, onMounted, reactive, ref, type PropType } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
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
  const sizes = getPageSizePreferences(100)
  const pagination = reactive({ page: 1, page_size: sizes.pageSize, total: 0 })
  const overviewDialog = ref(false)
  const overviewLoading = ref(false)
  const selectedOverview = ref<AffiliateUserOverview | null>(null)
  let debounceTimer: ReturnType<typeof setTimeout> | null = null
  onBeforeUnmount(() => { if (debounceTimer) clearTimeout(debounceTimer) })

  const searchLabel = computed(() => t(props.type === 'rebates'
    ? 'admin.affiliates.records.rebateSearchPlaceholder'
    : 'admin.affiliates.records.searchPlaceholder'))
  const allColumns = computed<Column[]>(() => {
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
        { key: 'order_amount', label: t('admin.affiliates.records.orderAmount'), sortable: true },
        { key: 'rebate_amount', label: t('admin.affiliates.records.rebateAmount') },
        { key: 'net_rebate_points', label: t('admin.affiliates.records.netRebatePoints') },
        { key: 'created_at', label: t('admin.affiliates.records.rebatedAt'), sortable: true },
        { key: 'recipient', label: t('admin.affiliates.records.recipient'), sortable: true },
        { key: 'reversed_points', label: t('admin.affiliates.records.reversedPoints') },
        { key: 'pay_amount', label: t('admin.affiliates.records.payAmount'), sortable: true },
        { key: 'payment_type', label: t('admin.affiliates.records.paymentType'), sortable: true },
        { key: 'order_status', label: t('admin.affiliates.records.orderStatus'), sortable: true },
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
  const columnSettings = useListColumns('affiliate-' + props.type, () => allColumns.value)
  const { columns } = columnSettings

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

  const request = usePageRequest(loading)
  function loadRecords() {
    if (debounceTimer) clearTimeout(debounceTimer)
    const params = buildParams()
    return request.load(pagination.page,
      page => fetchRecords({ ...params, page }),
      data => {
        records.value = data.items
        pagination.page = data.page
        pagination.page_size = data.page_size
        pagination.total = data.total
      },
      error => {
        records.value = []
        pagination.page = 1
        pagination.total = 0
        appStore.showError(extractI18nErrorMessage(error, t, 'admin.affiliates.errors', t('common.error')))
      },
    )
  }

  function debounceLoad() {
    request.cancel()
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

  function recordKey(row: AffiliateRecord) {
    if ('ledger_id' in row) return `transfer:${row.ledger_id}`
    if ('admin_event_id' in row && row.admin_event_id) return 'admin:' + row.admin_event_id
    if ('order_id' in row) return `rebate:${row.order_id}:${row.rebate_recipient}:${row.recipient_id}`
    return `invite:${row.inviter_id}:${row.invitee_id}`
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
      return () => (
        <div className="max-w-48 space-y-1">
          {cellProps.clickable ? (
            <LiquidButton type="button" variant="ghost" size="sm" className="max-w-full px-0 font-semibold"
              title={cellProps.email} onClick={() => emit('open', cellProps.id)}>
              <span className="truncate">{cellProps.email || '-'}</span>
            </LiquidButton>
          ) : (
            <div className="truncate font-semibold" title={cellProps.email}>{cellProps.email || '-'}</div>
          )}
          <div className="truncate text-xs text-muted-foreground tabular-nums" title={cellProps.id}>
            {cellProps.username && <>{cellProps.username} · </>}#{cellProps.id}
          </div>
        </div>
      )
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
              ? 'font-semibold tabular-nums'
              : 'tabular-nums',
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
          return h('span', { class: 'text-muted-foreground' }, '-')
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
    searchLabel,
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
    <AppLayout>
      {
        <AdminPageLayout
          {...ui.props({
            slots: {
              actions: () => (
                <>
                  {columnSettings.picker()}
                  <LiquidButton
                    variant="outline" size="icon" disabled={$.loading} onClick={$.loadRecords}
                    aria-label={$.t('common.refresh')} title={$.t('common.refresh')}
                  >
                    <Icon name="refresh" size="md" className={$.loading ? 'animate-spin' : ''} />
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
                      aria-label={$.searchLabel}
                      placeholder={$.searchLabel}
                      value={$.filters.search}
                      onInput={$.debounceLoad}
                      onChange={(event) => { $.filters.search = event.currentTarget.value }}
                    />
                  </InputGroup>
                  <div className="min-w-0 flex-[1_1_10rem] md:max-w-52">
                    <DateTimePicker
                      type="date"
                      title={$.t('admin.affiliates.records.startAt')}
                      placeholder={$.t('admin.affiliates.records.startAt')}
                      aria-label={$.t('admin.affiliates.records.startAt')}
                      modelValue={$.filters.start_at}
                      onUpdateModelValue={(value: string) => { $.filters.start_at = value }}
                      onChange={$.reloadFromFirstPage}
                    />
                  </div>
                  <div className="min-w-0 flex-[1_1_10rem] md:max-w-52">
                    <DateTimePicker
                      type="date"
                      title={$.t('admin.affiliates.records.endAt')}
                      placeholder={$.t('admin.affiliates.records.endAt')}
                      aria-label={$.t('admin.affiliates.records.endAt')}
                      modelValue={$.filters.end_at}
                      onUpdateModelValue={(value: string) => { $.filters.end_at = value }}
                      onChange={$.reloadFromFirstPage}
                    />
                  </div>
                </div>
              ),
              default: () => (
                <DataTable
                  {...ui.props({
                    columns: $.columns,
                    data: $.records,
                    rowKey: recordKey,
                    loading: $.loading,
                    serverSideSort: true,
                    defaultSortKey: 'created_at',
                    defaultSortOrder: 'desc',
                    sortStorageKey: $.sortStorageKey,
                    onSort: $.handleSort,
                    slots: {
                      'cell-inviter': ({ row }: any) => !row.inviter_id ? '—' : (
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
                        <code className="font-semibold tabular-nums">{row.aff_code || '-'}</code>
                      ),
                      'cell-order': ({ row }: { row: AffiliateRebateRecord }) => row.admin_event_id ? (
                        <div className="max-w-52 space-y-1">
                          <div className="font-semibold">{$.t('admin.affiliates.records.adminRecharge')}</div>
                          <div className="truncate text-xs tabular-nums text-muted-foreground" title={row.admin_event_id}>
                            {row.admin_event_id}
                          </div>
                        </div>
                      ) : (
                        <div className="max-w-52 space-y-1 tabular-nums">
                          <div className="font-semibold">#{row.order_id}</div>
                          <div className="truncate text-xs text-muted-foreground" title={row.out_trade_no ?? undefined}>
                            {row.out_trade_no}
                          </div>
                        </div>
                      ),
                      'cell-payment_type': ({ row }: { row: AffiliateRebateRecord }) => row.admin_event_id ? '—' : (
                        <LiquidBadge size="sm" variant="secondary">
                          {$.t('payment.methods.' + row.payment_type, row.payment_type || '-')}
                        </LiquidBadge>
                      ),
                      'cell-order_status': ({ row }: any) => (
                        <OrderStatusBadge {...ui.props({ status: row.order_status })} />
                      ),
                      'cell-total_rebate': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.total_rebate })} />
                      ),
                      'cell-order_amount': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.order_amount })} />
                      ),
                      'cell-pay_amount': ({ row }: { row: AffiliateRebateRecord }) => row.pay_amount == null ? '—' : (
                        <span className="tabular-nums">
                          {ui.text($.formatCNY(row.pay_amount))}
                        </span>
                      ),
                      'cell-rebate_amount': ({ row }: any) => (
                        <AmountText {...ui.props({ value: row.rebate_amount, strong: true })} />
                      ),
                      'cell-reversed_points': ({ row }: any) => (
                        <div className="grid gap-1">
                          {<AmountText {...ui.props({ value: row.reversed_points })} />}
                          {row.reserved_reversal_points > 0 ? (
                            <span className="text-xs text-muted-foreground tabular-nums">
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
                        <span className="text-xs text-muted-foreground tabular-nums">
                          {ui.text($.formatDateTime(row.created_at))}
                        </span>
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
