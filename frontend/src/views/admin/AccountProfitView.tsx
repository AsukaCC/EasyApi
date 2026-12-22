import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@asukacc/liquid-sc/table'
import { Checkbox } from '@asukacc/liquid-sc/checkbox'
import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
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
import './AccountProfitView.css'

import * as ui from '@/ui/view'

export default ui.view('AccountProfitView', [], [], [], (_ctx) => {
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
  const pageSize = ref(20)
  const total = ref(0)
  const sortBy = ref('created_at')
  const sortOrder = ref<'asc' | 'desc'>('desc')
  const showColumnsMenu = ref(false)
  const selectedAccount = ref<AccountProfitListItem | null>(null)
  const showProfit = ref(false)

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
  const columnVisibility = reactive({
    quota_7d: true,
    revenue: true,
    cost: true,
    tokens: true,
  })

  const visibleMetricColumns = computed(() =>
    metricColumns.value.filter((column) => columnVisibility[column.key]),
  )
  const tableColumnCount = computed(
    () => 4 + (columnVisibility.quota_7d ? 1 : 0) + visibleMetricColumns.value.length + 1,
  )

  function changePeriod(value: string) {
    if (value !== 'week' && value !== 'period_30d' && value !== 'lifetime') return
    if (period.value === value) return
    period.value = value
    page.value = 1
  }

  function updateFilter(key: string, value: string | number | boolean | null) {
    filters[key] = value === null ? '' : String(value)
  }

  function updatePlatform(value: string | number | boolean | null) {
    filters.platform = value === null ? '' : String(value)
    filters.subscription_tier = ''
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
      const result = await adminAPI.accounts.listProfit(page.value, pageSize.value, {
        search: filters.search || undefined,
        platform: filters.platform || undefined,
        subscription_tier: filters.subscription_tier || undefined,
        period: period.value,
        sort_by: metricSort ? period.value + '_' + sortBy.value : sortBy.value,
        sort_order: sortOrder.value,
      }, { signal })
      if (signal.aborted) return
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

  function reload() {
    page.value = 1
    void load()
  }

  function toggleSort(field: string) {
    if (sortBy.value === field) {
      sortOrder.value = sortOrder.value === 'asc' ? 'desc' : 'asc'
    } else {
      sortBy.value = field
      sortOrder.value = 'desc'
    }
    page.value = 1
  }

  function openProfit(account: AccountProfitListItem) {
    selectedAccount.value = account
    showProfit.value = true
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

  function sortableHead(field: string, label: string) {
    const active = sortBy.value === field
    const direction = sortOrder.value === 'asc' ? 'ascending' : 'descending'
    return (
      <TableHead key={field} aria-sort={active ? direction : undefined}>
        <LiquidButton type="button" variant="ghost" size="sm" className="-mx-2 gap-1 px-2"
          onClick={() => toggleSort(field)}>
          {label}
          {active && <Icon name={sortOrder.value === 'asc' ? 'chevronUp' : 'chevronDown'} size="xs" />}
        </LiquidButton>
      </TableHead>
    )
  }

  watch([period, page, pageSize, sortBy, sortOrder], () => void load())

  watch(
    () => filters.platform,
    async (platform) => {
      loadingTiers.value = true
      try {
        tiers.value = await adminAPI.accounts.listSubscriptionTiers(platform)
      } catch {
        tiers.value = []
      } finally {
        loadingTiers.value = false
      }
    },
    { immediate: true },
  )

  onMounted(() => void load())

  const $ = ui.bindings({
    t,
    showColumnsMenu,
    columnVisibility,
    period,
    periodOptions,
    changePeriod,
    metricColumns,
    loading,
    reload,
    filters,
    updateFilter,
    platformOptions,
    updatePlatform,
    tierOptions,
    loadingTiers,
    visibleMetricColumns,
    tableColumnCount,
    error,
    accounts,
    platformLabel,
    formatExpiry,
    quotaTitle,
    formatMetric,
    openProfit,
    page,
    total,
    pageSize,
    showProfit,
    selectedAccount,
  })
  return () => (
    <AppLayout data-s-e6c9d5fe7="">
      {
        <div data-s-e6c9d5fe7="" className="account-profit-view">
          {
            <AdminPageLayout
              {...ui.props({
                'data-s-e6c9d5fe7': '',
                slots: {
                  actions: () => (
                    <>
                      {
                        <div data-s-e6c9d5fe7="" className="account-profit-view__columns-menu-wrap">
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-e6c9d5fe7': '',
                                variant: 'outline',
                                type: 'button',
                                className: '',
                                title: $.t('admin.accounts.profit.viewColumns'),
                                'aria-expanded': $.showColumnsMenu,
                                onClick: () => {
                                  $.showColumnsMenu = !$.showColumnsMenu
                                },
                              })}
                            >
                              {<Icon {...ui.props({ 'data-s-e6c9d5fe7': '', name: 'grid', size: 'sm' })} />}
                            </LiquidButton>
                          }
                          {$.showColumnsMenu ? (
                            <div data-s-e6c9d5fe7="" className="account-profit-view__columns-menu">
                              <label data-s-e6c9d5fe7="" className="account-profit-view__column-option">
                                <Checkbox checked={$.columnVisibility.quota_7d}
                                  onCheckedChange={checked => { $.columnVisibility.quota_7d = checked }} />
                                {$.t('admin.accounts.profit.quota7d')}
                              </label>
                              {ui.list($.metricColumns, (column) => (
                                <label key={column.key} data-s-e6c9d5fe7="" className="account-profit-view__column-option">
                                  <Checkbox checked={$.columnVisibility[column.key]}
                                    onCheckedChange={checked => { $.columnVisibility[column.key] = checked }} />
                                  {column.label}
                                </label>
                              ))}
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-e6c9d5fe7': '',
                            variant: 'outline',
                            type: 'button',
                            className: '',
                            disabled: $.loading,
                            onClick: $.reload,
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-e6c9d5fe7': '', name: 'refresh', size: 'sm' })} />}{' '}
                          {ui.text($.t('common.refresh'))}
                        </LiquidButton>
                      }
                    </>
                  ),
                  filters: () => (
                    <div data-s-e6c9d5fe7="" className="account-profit-view__filters toolbar-surface">
                      {
                        <SearchInput
                          {...ui.props({
                            'data-s-e6c9d5fe7': '',
                            modelValue: $.filters.search,
                            placeholder: $.t('admin.accounts.searchAccounts'),
                            className: 'account-profit-view__search',
                            onUpdateModelValue: ($event: any) => {
                              $.updateFilter('search', $event)
                            },
                            onSearch: $.reload,
                          })}
                        />
                      }
                      <Select searchable={false} className="w-full min-w-0"
                        ariaLabel={$.t('admin.accounts.profit.periodLabel')}
                        modelValue={$.period} options={$.periodOptions} onUpdateModelValue={$.changePeriod} />
                      {
                        <Select
                          {...ui.props({
                            'data-s-e6c9d5fe7': '',
                            modelValue: $.filters.platform,
                            options: $.platformOptions,
                            onUpdateModelValue: $.updatePlatform,
                            onChange: $.reload,
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-e6c9d5fe7': '',
                            modelValue: $.filters.subscription_tier,
                            options: $.tierOptions,
                            disabled: $.loadingTiers,
                            onUpdateModelValue: ($event: any) => {
                              $.updateFilter('subscription_tier', $event)
                            },
                            onChange: $.reload,
                          })}
                        />
                      }
                    </div>
                  ),
                  default: () => (
                    <div className="table-wrapper min-w-0">
                      <Table glass={false} className="w-full whitespace-nowrap text-left text-sm tabular-nums">
                        <TableHeader className="text-muted-foreground">
                          <TableRow>
                            <TableHead>{$.t('admin.accounts.columns.name')}</TableHead>
                            <TableHead>{$.t('admin.accounts.columns.platform')}</TableHead>
                            <TableHead>{$.t('admin.accounts.columns.subscriptionTier')}</TableHead>
                            {sortableHead('expires_at', $.t('admin.accounts.columns.expiresAt'))}
                            {$.columnVisibility.quota_7d &&
                              sortableHead('quota_7d_utilization', $.t('admin.accounts.profit.quota7d'))}
                            {ui.list($.visibleMetricColumns, column => sortableHead(column.key, column.label))}
                            <TableHead>{$.t('admin.accounts.columns.actions')}</TableHead>
                          </TableRow>
                        </TableHeader>
                        <TableBody>
                          {$.loading || $.error || !$.accounts.length ? (
                            <TableRow>
                              <TableCell colSpan={$.tableColumnCount} className="text-center" role="status">
                                {$.loading ? (
                                  <LoadingState variant="section" />
                                ) : $.error ? (
                                  <span className="text-destructive">{$.error}</span>
                                ) : (
                                  <span className="text-muted-foreground">{$.t('admin.accounts.profit.listEmpty')}</span>
                                )}
                              </TableCell>
                            </TableRow>
                          ) : (
                            ui.list($.accounts, account => (
                              <TableRow key={account.id}>
                                <TableCell>
                                  <span className="block max-w-60 truncate font-semibold" title={account.name}>
                                    {account.name}
                                  </span>
                                  <small className="block max-w-60 truncate text-muted-foreground" title={account.id}>{account.id}</small>
                                </TableCell>
                                <TableCell>{$.platformLabel(account.platform)}</TableCell>
                                <TableCell>{account.subscription_tier || '—'}</TableCell>
                                <TableCell>{$.formatExpiry(account.expires_at)}</TableCell>
                                {$.columnVisibility.quota_7d && (
                                  <TableCell>
                                    {account.quota_7d.known ? (
                                      <span title={$.quotaTitle(account)}>{account.quota_7d.used_percent.toFixed(1)}%</span>
                                    ) : (
                                      <span className="text-muted-foreground">{$.t('admin.accounts.profit.quotaUnavailable')}</span>
                                    )}
                                  </TableCell>
                                )}
                                {ui.list($.visibleMetricColumns, column => (
                                  <TableCell key={column.key}>{$.formatMetric(account, column)}</TableCell>
                                ))}
                                <TableCell>
                                    <LiquidButton type="button" variant="outline" size="sm"
                                      onClick={() => $.openProfit(account)}>
                                      {$.t('admin.accounts.viewProfit')}
                                    </LiquidButton>
                                </TableCell>
                              </TableRow>
                            ))
                          )}
                        </TableBody>
                      </Table>
                    </div>
                  ),
                  pagination: () =>
                    $.total > 0 ? (
                      <Pagination
                        {...ui.props({
                          'data-s-e6c9d5fe7': '',
                          page: $.page,
                          total: $.total,
                          pageSize: $.pageSize,
                          onUpdatePage: ($event: any) => {
                            $.page = $event
                          },
                          onUpdatePageSize: ($event: any) => {
                            $.pageSize = $event
                          },
                        })}
                      />
                    ) : null,
                },
              })}
            />
          }
        </div>
      }
      {
        <AccountProfitModal
          {...ui.props({
            'data-s-e6c9d5fe7': '',
            period: $.period,
            show: $.showProfit,
            account: $.selectedAccount,
            onClose: () => {
              $.showProfit = false
              $.selectedAccount = null
            },
          })}
        />
      }
    </AppLayout>
  )
})
