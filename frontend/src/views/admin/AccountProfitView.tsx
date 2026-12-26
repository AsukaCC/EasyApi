import { readListPage } from '@/composables/usePageRequest'
import { useListColumns } from '@/composables/useListColumns'
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger,
} from '@asukacc/liquid-sc/dropdown-menu'
import { LiquidButton } from '@/components/liquid'
import DataTable from '@/components/common/DataTable'
import type { Column } from '@/components/common/types'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { getAccountExpiryState, SubscriptionTierBadge } from '@/components/admin/account/AccountTableCells'
import { computed, onMounted, onUnmounted, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import Pagination from '@/components/common/Pagination'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import SearchInput from '@/components/common/SearchInput'
import AccountProfitModal from '@/components/admin/account/AccountProfitModal'
import { adminAPI } from '@/api/admin'
import type { AccountProfitRange, AccountSubscriptionTierOption } from '@/api/admin/accounts'
import { extractApiErrorMessage } from '@/utils/apiError'
import { formatDateTime, formatNumber, formatPoints, formatUSD } from '@/utils/format'
import { accountPlatformOptions } from '@/utils/accountPlatforms'
import type { AccountPlatform, AccountProfitListItem, SelectOption } from '@/types'
import './AccountsView.css'

import * as ui from '@/ui/view'

export default ui.view('AccountProfitView', [], [], [], (ctx) => {
  type ProfitRow = { row: AccountProfitListItem }
  type SortOrder = 'asc' | 'desc'
  type MetricKey = 'revenue' | 'cost' | 'tokens'
  interface MetricColumn {
    key: MetricKey
    label: string
    value: 'revenue_points' | 'cost_usd' | 'tokens'
  }

  const { t } = useI18n()
  const accounts = ref<AccountProfitListItem[]>([])
  const tiers = ref<AccountSubscriptionTierOption[]>([])
  const loadingTiers = ref(false)
  const loading = ref(false)
  const error = ref('')
  const page = ref(1)
  const { pageSize: initialSize, pageSizes } = getPageSizePreferences(100)
  const pageSize = ref(initialSize)
  const total = ref(0)
  const sortBy = ref('created_at')
  const sortOrder = ref<SortOrder>('desc')
  const profitTable = ref<{ setSort: (key: string, order: SortOrder) => void } | null>(null)
  const selectedAccount = ref<AccountProfitListItem | null>(null)

  const filters = reactive<Record<string, string>>({
    search: '',
    platform: '',
    subscription_tier: '',
  })

  const platformOptions = computed<SelectOption[]>(() => [
    { value: '', label: t('admin.accounts.allPlatforms') },
    ...accountPlatformOptions(t),
  ])
  const tierOptions = computed<SelectOption[]>(() => [
    { value: '', label: t('admin.accounts.allSubscriptionTiers') },
    ...tiers.value.map((tier) => ({
      value: tier.value,
      label: `${tier.value === '__unrecognized__' ? t('admin.accounts.subscriptionTierUnrecognized') : tier.label} (${tier.account_count})`,
    })),
  ])
  const period = ref<AccountProfitRange>('week')
  const periodOptions = computed(() => [
    { value: 'week', label: t('admin.accounts.profit.week') },
    { value: 'period_30d', label: t('admin.accounts.profit.period30d') },
    { value: 'lifetime', label: t('admin.accounts.profit.lifetime') },
  ])
  const metricColumns = computed<MetricColumn[]>(() => [
    { key: 'revenue', label: t('admin.accounts.profit.revenuePoints'), value: 'revenue_points' },
    { key: 'cost', label: t('admin.accounts.profit.upstreamCost'), value: 'cost_usd' },
    { key: 'tokens', label: t('admin.accounts.profit.tokens'), value: 'tokens' },
  ])
  const optionalColumns = computed(() => [
    { key: 'quota_7d_utilization' as const, label: t('admin.accounts.profit.quota7d') },
    ...metricColumns.value,
  ])
  const allColumns = computed<Column[]>(() => [
    { key: 'name', label: t('admin.accounts.columns.name'), width: '20%', minWidth: '10rem' },
    { key: 'platform', label: t('admin.accounts.columns.platform'), width: '8%' },
    { key: 'subscription_tier', label: t('admin.accounts.columns.subscriptionTier') },
    { key: 'expires_at', label: t('admin.accounts.columns.expiresAt'), sortable: true },
    ...optionalColumns.value.map(({ key, label }) => ({
      key, label, sortable: true, cellClass: 'whitespace-nowrap tabular-nums',
    })),
    { key: 'actions', label: t('admin.accounts.columns.actions'), resizable: false },
  ])

  const columnSettings = useListColumns('account-profit', () => allColumns.value, ['platform', 'subscription_tier', 'expires_at'])
  const { columns } = columnSettings

  function changePeriod(value: string) {
    if (value !== 'week' && value !== 'period_30d' && value !== 'lifetime') return
    if (period.value === value) return
    period.value = value
    loadPage()
  }

  function updateFilter(key: 'platform' | 'subscription_tier', value: string | number | boolean | null) {
    filters[key] = String(value ?? '')
    if (key === 'platform') filters.subscription_tier = ''
    loadPage()
  }

  let request: AbortController | undefined
  onUnmounted(() => request?.abort())

  async function load() {
    request?.abort()
    request = new AbortController()
    const { signal } = request
    const metricSort = metricColumns.value.some(column => column.key === sortBy.value)
    loading.value = true
    error.value = ''
    try {
      const result = await readListPage(page.value, next => adminAPI.accounts.listProfit(next, pageSize.value, {
        search: filters.search || undefined,
        platform: filters.platform || undefined,
        subscription_tier: filters.subscription_tier || undefined,
        period: period.value,
        sort_by: metricSort ? period.value + '_' + sortBy.value : sortBy.value,
        sort_order: sortOrder.value,
      }, { signal }), () => !signal.aborted)
      if (signal.aborted) return
      page.value = result.page
      accounts.value = result.items
      total.value = result.total
    } catch (err) {
      if (signal.aborted) return
      error.value = extractApiErrorMessage(err, t('admin.accounts.profit.loadFailed'))
      accounts.value = []
      total.value = 0
    } finally {
      if (!signal.aborted) loading.value = false
    }
  }

  function loadPage(next = 1) {
    page.value = next
    void load()
  }

  function toggleSort(field: string) {
    // All profit metrics start with the highest values, including after switching columns.
    sortOrder.value = sortBy.value === field && sortOrder.value === 'desc' ? 'asc' : 'desc'
    sortBy.value = field
    profitTable.value?.setSort(field, sortOrder.value)
    loadPage()
  }

  function platformLabel(value: AccountPlatform) {
    return t(`admin.accounts.platforms.${value}`)
  }

  function formatExpiry(timestamp?: number | null) {
    return timestamp ? formatDateTime(new Date(timestamp * 1000)) : '-'
  }

  function quotaTitle(account: AccountProfitListItem) {
    const quota = account.quota_7d
    const reset = quota.reset_at ? formatDateTime(quota.reset_at) : '-'
    const observed = quota.observed_at ? formatDateTime(quota.observed_at) : '-'
    const remaining = t('admin.accounts.profit.quotaRemaining', { percent: quota.remaining_percent.toFixed(1) })
    return `${remaining}\n${t('admin.accounts.profit.quotaResetAt')}: ${reset}\n${t('admin.accounts.profit.quotaObservedAt')}: ${observed}`
  }

  function formatMetric(account: AccountProfitListItem, column: MetricColumn) {
    const amounts = account[period.value]
    if (!amounts) return '-'
    const value = amounts[column.value]
    if (column.value === 'cost_usd') return formatUSD(Number(value ?? 0))
    if (column.value === 'tokens') return formatNumber(Number(value ?? 0))
    return formatPoints(Number(value ?? 0))
  }

  let tierRequest = 0
  watch(
    () => filters.platform,
    async (platform) => {
      const current = ++tierRequest
      loadingTiers.value = true
      try {
        const result = await adminAPI.accounts.listSubscriptionTiers(platform)
        if (current === tierRequest) tiers.value = result
      } catch {
        if (current === tierRequest) tiers.value = []
      } finally {
        if (current === tierRequest) loadingTiers.value = false
      }
    },
    { immediate: true },
  )
  onMounted(() => void load())

  return () => (
    <AppLayout>
      <AdminPageLayout slots={{
        filters: () => (
          <div className="grid w-full min-w-0 grid-cols-2 gap-2 xl:grid-cols-[minmax(13rem,1.6fr)_repeat(3,minmax(8.5rem,1fr))]">
            <SearchInput className="col-span-2 md:col-span-1" modelValue={filters.search} placeholder={t('admin.accounts.searchAccounts')}
              onUpdateModelValue={value => { filters.search = value }} onSearch={() => loadPage()} />
            <Select searchable={false} className="w-full min-w-0" ariaLabel={t('admin.accounts.profit.periodLabel')}
              modelValue={period.value} options={periodOptions.value} onUpdateModelValue={changePeriod} />
            <Select searchable={false} className="w-full min-w-0" ariaLabel={t('admin.accounts.columns.platform')}
              modelValue={filters.platform} options={platformOptions.value}
              onUpdateModelValue={(value: string | null) => updateFilter('platform', value)} />
            <Select className="col-span-2 w-full min-w-0 md:col-span-1" ariaLabel={t('admin.accounts.columns.subscriptionTier')}
              modelValue={filters.subscription_tier} options={tierOptions.value} disabled={loadingTiers.value}
              onUpdateModelValue={(value: string | null) => updateFilter('subscription_tier', value)} />
          </div>
        ),
        actions: () => (
          <>
            <div className="md:hidden">
              <DropdownMenu>
                <DropdownMenuTrigger render={
                  <LiquidButton type="button" variant="outline" size="icon" aria-label={t('admin.accounts.profit.sort')} />
                }>
                  <Icon name="arrowsUpDown" size="sm" />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" glass={false} className="w-max min-w-48 bg-card text-left">
                  {columns.value.filter(column => column.sortable).map(({ key, label }) => (
                    <DropdownMenuItem key={key} onClick={() => toggleSort(key)}>
                      {label}
                      {sortBy.value === key && (
                        <span className="ml-auto inline-flex items-center text-primary">
                          <Icon name={sortOrder.value === 'asc' ? 'arrowUp' : 'arrowDown'} size="sm" />
                          <span className="sr-only">{t('admin.accounts.profit.' + sortOrder.value)}</span>
                        </span>
                      )}
                    </DropdownMenuItem>
                  ))}
                </DropdownMenuContent>
              </DropdownMenu>
            </div>
            {columnSettings.picker()}
            <LiquidButton type="button" variant="outline" disabled={loading.value} onClick={() => loadPage()}>
              <Icon name="refresh" size="sm" />
              {t('common.refresh')}
            </LiquidButton>
          </>
        ),
        default: () => (
          <div className="account-list">
            <DataTable ref={ctx.attach('profitTable', profitTable)} rowKey="id"
              columns={columns.value} data={accounts.value} loading={loading.value}
              serverSideSort defaultSortKey={sortBy.value} defaultSortOrder={sortOrder.value} onSort={toggleSort}
              expandableActions={false} estimateRowHeight={68} virtualizeThreshold={50}
              slots={{
                empty: () => (
                  <span role="status" className={error.value ? 'text-destructive' : 'text-muted-foreground'}>
                    {error.value || t('admin.accounts.profit.listEmpty')}
                  </span>
                ),
                ...Object.fromEntries(columns.value.filter(column => column.sortable).map(({ key, label }) => [
                  'header-' + key, () => (
                    <LiquidButton type="button" variant="ghost" size="sm" className="h-auto p-0 text-xs">
                      {label}
                    </LiquidButton>
                  ),
                ])),
                'cell-name': ({ row }: ProfitRow) => (
                  <div className="w-[min(56vw,16rem)] leading-5 text-muted-foreground md:w-0 md:min-w-full">
                    <div className="truncate font-semibold text-foreground" title={row.name}>{row.name}</div>
                    <div className="truncate text-xs tabular-nums" title={row.id}>{row.id}</div>
                  </div>
                ),
                'cell-platform': ({ row }: ProfitRow) => platformLabel(row.platform),
                'cell-subscription_tier': ({ row }: ProfitRow) => row.subscription_tier
                  ? <SubscriptionTierBadge tier={row.subscription_tier} />
                  : <span className="text-muted-foreground">—</span>,
                'cell-expires_at': ({ row }: ProfitRow) => (
                  <span className={'whitespace-nowrap tabular-nums account-expiry--' + getAccountExpiryState(row.expires_at)}>
                    {formatExpiry(row.expires_at)}
                  </span>
                ),
                'cell-quota_7d_utilization': ({ row }: ProfitRow) => row.quota_7d.known
                  ? <span className="tabular-nums" title={quotaTitle(row)}>{row.quota_7d.used_percent.toFixed(1)}%</span>
                  : <span className="text-muted-foreground">{t('admin.accounts.profit.quotaUnavailable')}</span>,
                ...Object.fromEntries(metricColumns.value.map(column => [
                  'cell-' + column.key, ({ row }: ProfitRow) => (
                    <span className="whitespace-nowrap tabular-nums">{formatMetric(row, column)}</span>
                  ),
                ])),
                'cell-actions': ({ row }: ProfitRow) => (
                  <LiquidButton type="button" variant="outline" size="sm" onClick={() => { selectedAccount.value = row }}>
                    {t('admin.accounts.viewProfit')}
                  </LiquidButton>
                ),
              }} />
          </div>
        ),
        pagination: () => !error.value && (
          <Pagination page={page.value} total={total.value} pageSize={pageSize.value} pageSizeOptions={pageSizes}
            onUpdatePage={(next: number) => { if (next !== page.value) loadPage(next) }}
            onUpdatePageSize={(size: number) => { pageSize.value = size; loadPage() }} />
        ),
      }} />
      <AccountProfitModal show={selectedAccount.value !== null} account={selectedAccount.value}
        period={period.value} onClose={() => { selectedAccount.value = null }} />
    </AppLayout>
  )
})
