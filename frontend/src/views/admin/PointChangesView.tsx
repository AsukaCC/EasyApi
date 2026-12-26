import { readListPage } from '@/composables/usePageRequest'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { useListColumns } from '@/composables/useListColumns'
import { ListFilterButton } from '@/components/layout/ListPage'
import { Badge } from '@asukacc/liquid-sc/badge'
import { LiquidButton } from '@/components/liquid'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { computed, onBeforeUnmount, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import DateRangePicker from '@/components/common/DateRangePicker'
import Icon from '@/components/icons/Icon'
import { listPointChanges, type PointChange, type PointChangeQuery } from '@/api/admin/pointChanges'
import { formatDateTime } from '@/utils/format'
import { parsePickerValue } from '@/utils/datetime'
import './PointChangesView.css'

import * as ui from '@/ui/view'

export default ui.view('PointChangesView', [], [], [], (_ctx) => {
  const { t, locale } = useI18n()
  const route = useRoute()
  const router = useRouter()
  const key = 'admin.users.pointChanges'
  const fixedUser = computed(() => (typeof route.query.user_id === 'string' ? route.query.user_id : ''))
  const userLabel = ref('')
  const expanded = ref(false)
  const filters = reactive({ keyword: '', source_type: '', point_type: '', direction: '' })
  const startDate = ref('')
  const endDate = ref('')
  const items = ref<PointChange[]>([])
  const total = ref(0)
  const page = ref(1)
  const sizes = getPageSizePreferences(100)
  const pageSize = ref(sizes.pageSize)
  const loading = ref(false)
  const error = ref('')
  let requestVersion = 0
  let applied: Omit<PointChangeQuery, 'page' | 'page_size'> = {}
  const sourceGroups = {
    payments: ['payment_order', 'payment_refund', 'redeem_code'],
    spending: ['api_usage', 'subscription_order', 'subscription_late_payment'],
    rewards: ['promo_code', 'auth_source_first_bind', 'affiliate_binding_inviter_reward',
      'affiliate_binding_invitee_reward', 'affiliate_transfer', 'affiliate_refund'],
    accounts: ['user_initial_balance', 'admin_adjustment'],
  }
  const sourceTypes = computed(() => [
    { value: '', label: t('common.all') },
    ...Object.entries(sourceGroups).flatMap(([group, sources]) => [
      { kind: 'group', value: group, label: t(`${key}.groups.${group}`) },
      ...sources.map(value => ({ value, label: t(`${key}.sources.${value}`) })),
    ]),
  ])
  const sourceLabels = computed(() => new Map(
    sourceTypes.value.filter(option => !('kind' in option) && option.value).map(option => [option.value, option.label]),
  ))
  const pointTypes = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'recharge', label: t('admin.users.rechargeBalance') },
    { value: 'bonus', label: t('admin.users.bonusBalance') },
  ])
  const directions = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'increase', label: t(`${key}.increase`) },
    { value: 'decrease', label: t(`${key}.decrease`) },
  ])
  const allColumns = computed(() => [
    { key: 'created_at', label: t(`${key}.date`) },
    { key: 'user', label: t(`${key}.user`), minWidth: '7rem' },
    { key: 'source_type', label: t(`${key}.origin`) },
    { key: 'point_type', label: t(`${key}.type`) },
    { key: 'amount', label: t(`${key}.amount`), align: 'end' },
    { key: 'balance', label: t(`${key}.balance`), align: 'end' },
    { key: 'source', label: t('admin.users.notes'), minWidth: '5rem' },
  ])
  const columnSettings = useListColumns('point-changes', () => allColumns.value)
  const { columns } = columnSettings
  const formatter = computed(() => new Intl.NumberFormat(locale.value, { maximumFractionDigits: 8 }))
  const points = (value: number) => formatter.value.format(value)
  const signed = (value: number) => `${value > 0 ? '+' : ''}${points(value)}`
  const creditReasons = new Map([
    ['payment_order', 'recharge'],
    ['redeem_code', 'redeem'],
    ['promo_code', 'promotion'],
    ['affiliate_transfer', 'affiliate'],
  ])
  function reason(row: PointChange) {
    if (row.action === 'capture') return t('admin.users.walletActions.capture')
    if (row.source_type === 'payment_refund')
      return t(`${key}.${row.action === 'release' ? 'refundRestore' : 'refundRecovery'}`)
    if (row.source_type === 'affiliate_refund')
      return t(`${key}.${row.action === 'release' ? 'refundRestore' : 'affiliateRecovery'}`)
    if (row.source_type === 'admin_adjustment') return t('admin.users.walletActions.adjust')
    if (row.action === 'credit' || row.action === 'bonus') {
      if (row.source_type === 'payment_order' && row.point_type === 'bonus')
        return t('admin.users.rechargeTierBonus')
      const credit = creditReasons.get(row.source_type)
      if (credit) return t(`${key}.${credit}`)
    }
    return ['credit', 'bonus', 'debit', 'hold', 'release', 'expire', 'refund', 'adjust'].includes(row.action)
      ? t(`admin.users.walletActions.${row.action}`)
      : row.action
  }
  async function load() {
    const version = ++requestVersion
    loading.value = true
    error.value = ''
    try {
      const data = await readListPage(page.value, next => listPointChanges({
        ...applied,
        user_id: fixedUser.value || undefined,
        page: next,
        page_size: pageSize.value,
      }), () => version === requestVersion)
      if (version !== requestVersion) return
      page.value = data.page
      items.value = data.items
      total.value = data.total
      const first = data.items[0]
      if (fixedUser.value && first?.user_id === fixedUser.value) {
        userLabel.value = first.email || first.username
      }
    } catch {
      if (version !== requestVersion) return
      items.value = []
      total.value = 0
      error.value = t(`${key}.loadFailed`)
    } finally {
      if (version === requestVersion) loading.value = false
    }
  }
  function search() {
    const start = startDate.value ? parsePickerValue(startDate.value, 'date') : null
    const end = endDate.value ? parsePickerValue(endDate.value, 'date') : null
    if ((startDate.value && !start) || (endDate.value && !end) || (start && end && end.isBefore(start))) {
      error.value = t(`${key}.invalidDate`)
      return
    }
    applied = {
      ...filters,
      keyword: filters.keyword.trim(),
      start_time: start?.startOf('day').toISOString(),
      end_time: end?.add(1, 'day').startOf('day').toISOString(),
    }
    page.value = 1
    void load()
  }
  function reset() {
    Object.assign(filters, { keyword: '', source_type: '', point_type: '', direction: '' })
    startDate.value = ''
    endDate.value = ''
    search()
  }
  function changePage(value: number) {
    page.value = value
    void load()
  }
  function changeSize(value: number) {
    pageSize.value = Math.min(value, 100)
    page.value = 1
    void load()
  }
  watch(fixedUser, () => {
    userLabel.value = ''
    reset()
  }, { immediate: true })
  onBeforeUnmount(() => {
    requestVersion++
  })

  const selectFilter = (field: 'point_type' | 'direction', label: string, options: unknown[]) => (
    <div className="min-w-0">
      <span className="input-label">{label}</span>
      <Select {...ui.props({
        options,
        'aria-label': label,
        modelValue: filters[field],
        onUpdateModelValue: (value: string) => { filters[field] = value },
      })} />
    </div>
  )

  return () => (
    <AppLayout>
      <AdminPageLayout slots={{
        filters: () => (
          <>
            <form id="point-change-search" className="point-changes__filters"
              onSubmit={event => { event.preventDefault(); search() }}>
              <InputGroup>
                <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
                <InputGroupInput type="search" aria-label={t(`${key}.keyword`)} placeholder={t(`${key}.keyword`)} value={filters.keyword}
                  onChange={event => { filters.keyword = event.currentTarget.value }} />
              </InputGroup>
              <Select ariaLabel={t(`${key}.origin`)} modelValue={filters.source_type} options={sourceTypes.value}
                onUpdateModelValue={(value: string) => { filters.source_type = value }} />
              <DateRangePicker startDate={startDate.value} endDate={endDate.value}
                onUpdateStartDate={(value: string) => { startDate.value = value }}
                onUpdateEndDate={(value: string) => { endDate.value = value }} />
              <ListFilterButton expanded={expanded.value} count={Number(!!filters.point_type) + Number(!!filters.direction)}
                onClick={() => { expanded.value = !expanded.value }} />
            </form>
            {fixedUser.value && (
              <div className="flex flex-wrap items-center gap-2">
                <span className="wrap-anywhere">
                  {t(`${key}.selectedUser`)}{userLabel.value && ` · ${userLabel.value}`}
                </span>
                <LiquidButton variant="ghost" size="sm" type="button" onClick={() => router.replace({ path: route.path })}>
                  {t(`${key}.allUsers`)}
                </LiquidButton>
              </div>
            )}
            {error.value && <p className="text-destructive" role="alert">{error.value}</p>}
          </>
        ),
        expanded: () => expanded.value && (
          <div className="grid w-full grid-cols-2 gap-2 sm:max-w-md">
            {selectFilter('point_type', t(`${key}.type`), pointTypes.value)}
            {selectFilter('direction', t(`${key}.direction`), directions.value)}
          </div>
        ),
        actions: () => (
          <>
            {columnSettings.picker()}
            <LiquidButton disabled={loading.value} type="submit" form="point-change-search">
              <Icon name="search" size="sm" />{t('common.search')}
            </LiquidButton>
            <LiquidButton variant="outline" type="button" disabled={loading.value} onClick={reset}>
              {t('common.reset')}
            </LiquidButton>
          </>
        ),
        default: () => (
          <DataTable {...ui.props({
            className: 'point-changes__table',
            columns: columns.value,
            data: items.value,
            loading: loading.value,
            rowKey: 'id',
            slots: {
              'cell-created_at': ({ row }: { row: PointChange }) => (
                <span className="tabular-nums">{formatDateTime(row.created_at)}</span>
              ),
              'cell-user': ({ row }: { row: PointChange }) => (
                <div className="point-changes__detail">
                  <strong className="font-semibold">{row.email}</strong>
                  {row.username && <small>{row.username}</small>}
                </div>
              ),
              'cell-source_type': ({ row }: { row: PointChange }) => {
                const source = sourceLabels.value.get(row.source_type) || row.source_type
                const action = reason(row)
                return (
                  <div className="point-changes__detail">
                    <span className="font-medium">{source || action || '—'}</span>
                    {source && action && action !== source && <small>{action}</small>}
                  </div>
                )
              },
              'cell-point_type': ({ row }: { row: PointChange }) => (
                <Badge size="sm" variant={row.point_type === 'bonus' ? 'success' : 'info'}>
                  {t(row.point_type === 'bonus' ? 'admin.users.bonusBalance' : 'admin.users.rechargeBalance')}
                </Badge>
              ),
              'cell-amount': ({ row }: { row: PointChange }) => (
                <div className="point-changes__detail tabular-nums">
                  <span className="font-semibold" style={{ color: row.amount > 0 ? 'var(--color-text-success)'
                    : row.amount < 0 ? 'var(--color-text-danger)' : undefined }}>{signed(row.amount)}</span>
                  {!!row.frozen_amount && <small>{t(`${key}.frozen`)} {signed(row.frozen_amount)}</small>}
                </div>
              ),
              'cell-balance': ({ row }: { row: PointChange }) =>
                row.balance_before !== null && row.balance_after !== null ? (
                  <span className="tabular-nums">
                    <span className="text-muted-foreground">{points(row.balance_before)} → </span>
                    {points(row.balance_after)}
                  </span>
                ) : <span title={t(`${key}.snapshotUnavailable`)}>-</span>,
              'cell-source': ({ row }: { row: PointChange }) => {
                const note = row.notes?.trim()
                return (
                  <div className="point-changes__detail">
                    {note && note !== row.source_id ? note : '—'}
                  </div>
                )
              },
            },
          })} />
        ),
        pagination: () => (
          <Pagination {...ui.props({
            total: total.value,
            page: page.value,
            pageSize: pageSize.value,
            pageSizeOptions: sizes.pageSizes,
            onUpdatePage: changePage,
            onUpdatePageSize: changeSize,
          })} />
        ),
      }} />
    </AppLayout>
  )
})
