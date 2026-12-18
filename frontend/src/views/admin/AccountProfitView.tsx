import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import SearchInput from '@/components/common/SearchInput'
import AccountProfitModal from '@/components/admin/account/AccountProfitModal'
import { adminAPI } from '@/api/admin'
import type { AccountSubscriptionTierOption } from '@/api/admin/accounts'
import { extractApiErrorMessage } from '@/utils/apiError'
import { formatDateTime, formatNumber, formatPoints, formatUSD } from '@/utils/format'
import { accountPlatformOptions } from '@/utils/accountPlatforms'
import type { AccountPlatform, AccountProfitListItem, SelectOption } from '@/types'
import './AccountProfitView.css'

import * as ui from '@/ui/view'

export default ui.view('AccountProfitView', [], [], [], (_ctx) => {
  type MetricGroup = 'period' | 'recent' | 'lifetime'
  type MetricKey =
    | 'period_7d_revenue'
    | 'period_7d_cost'
    | 'period_7d_profit'
    | 'period_7d_tokens'
    | 'period_30d_revenue'
    | 'period_30d_cost'
    | 'period_30d_subscription_cost'
    | 'period_30d_profit'
    | 'period_30d_tokens'
    | 'lifetime_revenue'
    | 'lifetime_cost'
    | 'lifetime_profit'
    | 'lifetime_tokens'
    | 'quota_7d'

  interface MetricColumn {
    key: MetricKey
    group: MetricGroup
    label: string
    sortBy: string
    value: 'revenue_points' | 'cost_usd' | 'profit_points' | 'tokens' | 'subscription_cost_points'
  }

  const metricGroups: MetricGroup[] = ['period', 'recent', 'lifetime']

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
  const costAccount = ref<AccountProfitListItem | null>(null)
  const showCostEditor = ref(false)
  const costInput = ref('')
  const costSaving = ref(false)
  const costError = ref('')

  const filters = reactive<Record<string, string>>({
    search: '',
    platform: '',
    status: '',
    expiry_status: '',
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
  const statusOptions = computed<SelectOption[]>(() => [
    { value: '', label: t('admin.accounts.allStatus') },
    { value: 'active', label: t('admin.accounts.status.active') },
    { value: 'inactive', label: t('admin.accounts.status.inactive') },
    { value: 'error', label: t('admin.accounts.status.error') },
    { value: 'rate_limited', label: t('admin.accounts.status.rateLimited') },
    { value: 'temp_unschedulable', label: t('admin.accounts.status.tempUnschedulable') },
    { value: 'unschedulable', label: t('admin.accounts.status.unschedulable') },
  ])
  const expiryOptions = computed<SelectOption[]>(() => [
    { value: '', label: t('admin.accounts.allExpiryStatuses') },
    { value: 'expiring', label: t('admin.accounts.expiringWithin7Days') },
    { value: 'expired', label: t('admin.accounts.expiredAccounts') },
  ])

  const metricColumns = computed<MetricColumn[]>(() => [
    {
      key: 'period_7d_revenue',
      group: 'period',
      label: t('admin.accounts.profit.revenuePoints'),
      sortBy: 'period_7d_revenue',
      value: 'revenue_points',
    },
    {
      key: 'period_7d_cost',
      group: 'period',
      label: t('admin.accounts.profit.upstreamCost'),
      sortBy: 'period_7d_cost',
      value: 'cost_usd',
    },
    {
      key: 'period_7d_profit',
      group: 'period',
      label: t('admin.accounts.profit.profit'),
      sortBy: 'period_7d_profit',
      value: 'profit_points',
    },
    {
      key: 'period_7d_tokens',
      group: 'period',
      label: t('admin.accounts.profit.tokens'),
      sortBy: 'period_7d_tokens',
      value: 'tokens',
    },
    {
      key: 'period_30d_revenue',
      group: 'recent',
      label: t('admin.accounts.profit.revenuePoints'),
      sortBy: 'period_30d_revenue',
      value: 'revenue_points',
    },
    {
      key: 'period_30d_cost',
      group: 'recent',
      label: t('admin.accounts.profit.upstreamCost'),
      sortBy: 'period_30d_cost',
      value: 'cost_usd',
    },
    {
      key: 'period_30d_subscription_cost',
      group: 'recent',
      label: t('admin.accounts.profit.subscriptionCost'),
      sortBy: 'period_30d_subscription_cost',
      value: 'subscription_cost_points',
    },
    {
      key: 'period_30d_profit',
      group: 'recent',
      label: t('admin.accounts.profit.profit'),
      sortBy: 'period_30d_profit',
      value: 'profit_points',
    },
    {
      key: 'period_30d_tokens',
      group: 'recent',
      label: t('admin.accounts.profit.tokens'),
      sortBy: 'period_30d_tokens',
      value: 'tokens',
    },
    {
      key: 'lifetime_revenue',
      group: 'lifetime',
      label: t('admin.accounts.profit.revenuePoints'),
      sortBy: 'lifetime_revenue',
      value: 'revenue_points',
    },
    {
      key: 'lifetime_cost',
      group: 'lifetime',
      label: t('admin.accounts.profit.upstreamCost'),
      sortBy: 'lifetime_cost',
      value: 'cost_usd',
    },
    {
      key: 'lifetime_profit',
      group: 'lifetime',
      label: t('admin.accounts.profit.profit'),
      sortBy: 'lifetime_profit',
      value: 'profit_points',
    },
    {
      key: 'lifetime_tokens',
      group: 'lifetime',
      label: t('admin.accounts.profit.tokens'),
      sortBy: 'lifetime_tokens',
      value: 'tokens',
    },
  ])

  const columnVisibility = reactive<Record<MetricKey, boolean>>({
    quota_7d: true,
    period_7d_revenue: true,
    period_7d_cost: true,
    period_7d_profit: false,
    period_7d_tokens: true,
    period_30d_revenue: true,
    period_30d_cost: true,
    period_30d_subscription_cost: true,
    period_30d_profit: false,
    period_30d_tokens: true,
    lifetime_revenue: true,
    lifetime_cost: true,
    lifetime_profit: false,
    lifetime_tokens: true,
  })

  const visibleMetricColumns = computed(() =>
    metricColumns.value.filter((column) => columnVisibility[column.key]),
  )
  const tableColumnCount = computed(
    () => 4 + (columnVisibility.quota_7d ? 1 : 0) + visibleMetricColumns.value.length + 1,
  )

  function hasVisible(key: MetricKey): boolean {
    return columnVisibility[key]
  }

  function visibleGroupCount(group: MetricGroup): number {
    return visibleMetricColumns.value.filter((column) => column.group === group).length
  }

  function updateFilter(key: string, value: string | number | boolean | null) {
    filters[key] = value === null ? '' : String(value)
  }

  function updatePlatform(value: string | number | boolean | null) {
    filters.platform = value === null ? '' : String(value)
    filters.subscription_tier = ''
  }

  async function load() {
    loading.value = true
    error.value = ''
    try {
      const result = await adminAPI.accounts.listProfit(page.value, pageSize.value, {
        search: filters.search || undefined,
        platform: filters.platform || undefined,
        status: filters.status || undefined,
        expiry_status: filters.expiry_status || undefined,
        subscription_tier: filters.subscription_tier || undefined,
        sort_by: sortBy.value,
        sort_order: sortOrder.value,
      })
      accounts.value = result.items
      total.value = result.total
    } catch (err) {
      error.value = extractApiErrorMessage(err, t('admin.accounts.profit.loadFailed'))
      accounts.value = []
      total.value = 0
    } finally {
      loading.value = false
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

  function openCostEditor(account: AccountProfitListItem) {
    costAccount.value = account
    costInput.value = account.subscription_cost_points == null ? '' : String(account.subscription_cost_points)
    costError.value = ''
    showCostEditor.value = true
  }

  function resetCostEditor() {
    showCostEditor.value = false
    costAccount.value = null
    costError.value = ''
  }

  function closeCostEditor() {
    if (costSaving.value) return
    resetCostEditor()
  }

  async function saveCost(clear = false) {
    const account = costAccount.value
    if (!account || costSaving.value) return

    let value: number | null = null
    if (!clear) {
      // Native number inputs may update v-model with a number rather than text.
      const raw = costInput.value == null ? '' : String(costInput.value).trim()
      if (raw !== '') {
        const parsed = Number(raw)
        if (!Number.isFinite(parsed) || parsed < 0) {
          costError.value = t('admin.accounts.profit.subscriptionCostInvalid')
          return
        }
        value = parsed
      }
    }

    costSaving.value = true
    costError.value = ''
    try {
      await adminAPI.accounts.updateProfitSettings(account.id, { subscription_cost_points: value })
      resetCostEditor()
      await load()
    } catch (err) {
      costError.value = extractApiErrorMessage(err, t('admin.accounts.profit.loadFailed'))
    } finally {
      costSaving.value = false
    }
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
    return `${t('admin.accounts.profit.quotaResetAt')}: ${reset}\n${t('admin.accounts.profit.quotaObservedAt')}: ${observed}`
  }

  function metricPeriod(account: AccountProfitListItem, column: MetricColumn) {
    if (column.group === 'period') return account.period_7d
    if (column.group === 'recent') return account.period_30d
    return account.lifetime
  }

  function formatMetric(account: AccountProfitListItem, column: MetricColumn) {
    if (column.value === 'subscription_cost_points') {
      if (!account.period_30d) return '-'
      return account.subscription_cost_points == null
        ? t('admin.accounts.profit.subscriptionCostUnset')
        : formatPoints(account.subscription_cost_points)
    }
    const period = metricPeriod(account, column)
    if (!period) return '-'
    const value = period[column.value]
    if (column.value === 'cost_usd') return formatUSD(Number(value ?? 0))
    if (column.value === 'tokens') return formatNumber(Number(value ?? 0))
    return formatPoints(Number(value ?? 0))
  }

  function metricClass(column: MetricColumn) {
    if (column.value === 'revenue_points') return 'is-revenue'
    if (column.value === 'cost_usd') return 'is-cost'
    if (column.value === 'subscription_cost_points') return 'is-subscription-cost'
    if (column.value === 'profit_points') return 'is-profit'
    return 'is-tokens'
  }

  function metricGroupLabel(group: MetricGroup) {
    if (group === 'period') return t('admin.accounts.profit.period7d')
    if (group === 'recent') return t('admin.accounts.profit.period30d')
    return t('admin.accounts.profit.lifetime')
  }

  watch([page, pageSize, sortBy, sortOrder], () => void load())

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
    metricGroups,
    metricGroupLabel,
    metricColumns,
    loading,
    reload,
    filters,
    updateFilter,
    platformOptions,
    updatePlatform,
    tierOptions,
    loadingTiers,
    statusOptions,
    expiryOptions,
    toggleSort,
    sortOrder,
    sortBy,
    hasVisible,
    visibleGroupCount,
    visibleMetricColumns,
    metricClass,
    tableColumnCount,
    error,
    accounts,
    platformLabel,
    formatExpiry,
    quotaTitle,
    formatMetric,
    openCostEditor,
    openProfit,
    page,
    total,
    pageSize,
    showProfit,
    selectedAccount,
    showCostEditor,
    closeCostEditor,
    costSaving,
    saveCost,
    costAccount,
    costInput,
    costError,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-e6c9d5fe7': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <div data-s-e6c9d5fe7="" className="account-profit-view__columns-menu-wrap">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-e6c9d5fe7': '',
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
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
                      {
                        <div data-s-e6c9d5fe7="" className="account-profit-view__column-group">
                          {
                            <span data-s-e6c9d5fe7="" className="account-profit-view__column-group-title">
                              {ui.text($.t('admin.accounts.profit.quota7d'))}
                            </span>
                          }
                          {
                            <label data-s-e6c9d5fe7="" className="account-profit-view__column-option">
                              {
                                <input
                                  {...ui.dom(
                                    { 'data-s-e6c9d5fe7': '', type: 'checkbox' },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.columnVisibility.quota_7d,
                                      ($next: any) => {
                                        $.columnVisibility.quota_7d = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span data-s-e6c9d5fe7="">
                                  {ui.text($.t('admin.accounts.profit.quota7d'))}
                                </span>
                              }
                            </label>
                          }
                        </div>
                      }
                      {ui.list($.metricGroups, (group) => (
                        <div key={group} data-s-e6c9d5fe7="" className="account-profit-view__column-group">
                          {
                            <span data-s-e6c9d5fe7="" className="account-profit-view__column-group-title">
                              {ui.text($.metricGroupLabel(group))}
                            </span>
                          }
                          {ui.list(
                            $.metricColumns.filter((item) => item.group === group),
                            (column) => (
                              <label
                                key={column.key}
                                data-s-e6c9d5fe7=""
                                className="account-profit-view__column-option"
                              >
                                {
                                  <input
                                    {...ui.dom(
                                      { 'data-s-e6c9d5fe7': '', type: 'checkbox' },
                                      ui.control(
                                        'input',
                                        'checkbox',
                                        $.columnVisibility[column.key],
                                        ($next: any) => {
                                          $.columnVisibility[column.key] = $next
                                        },
                                        [],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {<span data-s-e6c9d5fe7="">{ui.text(column.label)}</span>}
                              </label>
                            ),
                          )}
                        </div>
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
                    className: 'btn btn-secondary',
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
        },
      })}
    >
      {
        <div data-s-e6c9d5fe7="" className="account-profit-view">
          {
            <TablePageLayout
              {...ui.props({
                'data-s-e6c9d5fe7': '',
                slots: {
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
                      {
                        <Select
                          {...ui.props({
                            'data-s-e6c9d5fe7': '',
                            modelValue: $.filters.status,
                            options: $.statusOptions,
                            onUpdateModelValue: ($event: any) => {
                              $.updateFilter('status', $event)
                            },
                            onChange: $.reload,
                          })}
                        />
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-e6c9d5fe7': '',
                            modelValue: $.filters.expiry_status,
                            options: $.expiryOptions,
                            onUpdateModelValue: ($event: any) => {
                              $.updateFilter('expiry_status', $event)
                            },
                            onChange: $.reload,
                          })}
                        />
                      }
                    </div>
                  ),
                  table: () => (
                    <div data-s-e6c9d5fe7="" className="account-profit-view__table-wrap">
                      {
                        <table data-s-e6c9d5fe7="" className="account-profit-view__table">
                          {
                            <thead data-s-e6c9d5fe7="">
                              {
                                <tr data-s-e6c9d5fe7="" className="account-profit-view__group-row">
                                  {
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        rowSpan: '2',
                                        className: 'is-sticky is-account-column',
                                      })}
                                    >
                                      {ui.text($.t('admin.accounts.columns.name'))}
                                    </th>
                                  }
                                  {
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        rowSpan: '2',
                                        className: 'is-sticky is-platform-column',
                                      })}
                                    >
                                      {ui.text($.t('admin.accounts.columns.platform'))}
                                    </th>
                                  }
                                  {
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        rowSpan: '2',
                                        className: 'is-sticky is-tier-column',
                                      })}
                                    >
                                      {ui.text($.t('admin.accounts.columns.subscriptionTier'))}
                                    </th>
                                  }
                                  {
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        rowSpan: '2',
                                        className:
                                          'is-expiry-column account-profit-view__group account-profit-view__group--identity',
                                      })}
                                    >
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-e6c9d5fe7': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            className: 'account-profit-view__sort-button',
                                            onClick: () => {
                                              $.toggleSort('expires_at')
                                            },
                                          })}
                                        >
                                          {ui.text($.t('admin.accounts.columns.expiresAt'))}{' '}
                                          {$.sortBy === 'expires_at' ? (
                                            <Icon
                                              {...ui.props({
                                                'data-s-e6c9d5fe7': '',
                                                name: $.sortOrder === 'asc' ? 'chevronUp' : 'chevronDown',
                                                size: 'xs',
                                              })}
                                            />
                                          ) : null}
                                        </LiquidButton>
                                      }
                                    </th>
                                  }
                                  {$.hasVisible('quota_7d') ? (
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        rowSpan: '2',
                                        className:
                                          'is-quota-column account-profit-view__group account-profit-view__group--quota',
                                      })}
                                    >
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-e6c9d5fe7': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            className: 'account-profit-view__sort-button',
                                            onClick: () => {
                                              $.toggleSort('quota_7d_utilization')
                                            },
                                          })}
                                        >
                                          {ui.text($.t('admin.accounts.profit.quota7d'))}{' '}
                                          {$.sortBy === 'quota_7d_utilization' ? (
                                            <Icon
                                              {...ui.props({
                                                'data-s-e6c9d5fe7': '',
                                                name: $.sortOrder === 'asc' ? 'chevronUp' : 'chevronDown',
                                                size: 'xs',
                                              })}
                                            />
                                          ) : null}
                                        </LiquidButton>
                                      }
                                    </th>
                                  ) : null}
                                  {$.visibleGroupCount('period') ? (
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        colSpan: $.visibleGroupCount('period'),
                                        className:
                                          'account-profit-view__group account-profit-view__group--period',
                                      })}
                                    >
                                      {ui.text($.t('admin.accounts.profit.period7d'))}
                                    </th>
                                  ) : null}
                                  {$.visibleGroupCount('recent') ? (
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        colSpan: $.visibleGroupCount('recent'),
                                        className:
                                          'account-profit-view__group account-profit-view__group--recent',
                                      })}
                                    >
                                      {ui.text($.t('admin.accounts.profit.period30d'))}
                                    </th>
                                  ) : null}
                                  {$.visibleGroupCount('lifetime') ? (
                                    <th
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        colSpan: $.visibleGroupCount('lifetime'),
                                        className:
                                          'account-profit-view__group account-profit-view__group--lifetime',
                                      })}
                                    >
                                      {ui.text($.t('admin.accounts.profit.lifetime'))}
                                    </th>
                                  ) : null}
                                  {
                                    <th {...ui.dom({ 'data-s-e6c9d5fe7': '', rowSpan: '2' })}>
                                      {ui.text($.t('admin.accounts.columns.actions'))}
                                    </th>
                                  }
                                </tr>
                              }
                              {
                                <tr data-s-e6c9d5fe7="" className="account-profit-view__metric-row">
                                  {ui.list($.visibleMetricColumns, (column) => (
                                    <th
                                      key={column.key}
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        className: [
                                          'account-profit-view__metric-header',
                                          $.metricClass(column),
                                          `is-group-${column.group}`,
                                        ],
                                      })}
                                    >
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-e6c9d5fe7': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            className: 'account-profit-view__sort-button',
                                            onClick: () => {
                                              $.toggleSort(column.sortBy)
                                            },
                                          })}
                                        >
                                          {ui.text(column.label)}{' '}
                                          {$.sortBy === column.sortBy ? (
                                            <Icon
                                              {...ui.props({
                                                'data-s-e6c9d5fe7': '',
                                                name: $.sortOrder === 'asc' ? 'chevronUp' : 'chevronDown',
                                                size: 'xs',
                                              })}
                                            />
                                          ) : null}
                                        </LiquidButton>
                                      }
                                    </th>
                                  ))}
                                </tr>
                              }
                            </thead>
                          }
                          {
                            <tbody data-s-e6c9d5fe7="">
                              {$.loading ? (
                                <tr data-s-e6c9d5fe7="">
                                  {
                                    <td {...ui.dom({ 'data-s-e6c9d5fe7': '', colSpan: $.tableColumnCount })}>
                                      {
                                        <LoadingState
                                          {...ui.props({ 'data-s-e6c9d5fe7': '', variant: 'section' })}
                                        />
                                      }
                                    </td>
                                  }
                                </tr>
                              ) : $.error ? (
                                <tr data-s-e6c9d5fe7="">
                                  {
                                    <td
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        colSpan: $.tableColumnCount,
                                        className: 'account-profit-view__state is-error',
                                      })}
                                    >
                                      {ui.text($.error)}
                                    </td>
                                  }
                                </tr>
                              ) : !$.accounts.length ? (
                                <tr data-s-e6c9d5fe7="">
                                  {
                                    <td
                                      {...ui.dom({
                                        'data-s-e6c9d5fe7': '',
                                        colSpan: $.tableColumnCount,
                                        className: 'account-profit-view__state',
                                      })}
                                    >
                                      {ui.text($.t('admin.accounts.profit.listEmpty'))}
                                    </td>
                                  }
                                </tr>
                              ) : (
                                ui.list($.accounts, (account) => (
                                  <tr key={account.id} data-s-e6c9d5fe7="">
                                    {
                                      <td data-s-e6c9d5fe7="" className="is-sticky is-account-column">
                                        {
                                          <div
                                            data-s-e6c9d5fe7=""
                                            className="account-profit-view__account-name"
                                          >
                                            {ui.text(account.name)}
                                          </div>
                                        }
                                        {
                                          <small
                                            data-s-e6c9d5fe7=""
                                            className="account-profit-view__account-id"
                                          >
                                            {ui.text(account.id)}
                                          </small>
                                        }
                                      </td>
                                    }
                                    {
                                      <td data-s-e6c9d5fe7="" className="is-sticky is-platform-column">
                                        {
                                          <span data-s-e6c9d5fe7="" className="account-profit-view__platform">
                                            {ui.text($.platformLabel(account.platform))}
                                          </span>
                                        }
                                      </td>
                                    }
                                    {
                                      <td data-s-e6c9d5fe7="" className="is-sticky is-tier-column">
                                        {
                                          <span data-s-e6c9d5fe7="" className="account-profit-view__tier">
                                            {ui.text(account.subscription_tier || '-')}
                                          </span>
                                        }
                                      </td>
                                    }
                                    {
                                      <td data-s-e6c9d5fe7="" className="is-expiry-column">
                                        {
                                          <span data-s-e6c9d5fe7="" className="account-profit-view__expiry">
                                            {ui.text($.formatExpiry(account.expires_at))}
                                          </span>
                                        }
                                      </td>
                                    }
                                    {$.hasVisible('quota_7d') ? (
                                      <td data-s-e6c9d5fe7="" className="is-quota-column">
                                        {account.quota_7d.known ? (
                                          <div
                                            {...ui.dom({
                                              'data-s-e6c9d5fe7': '',
                                              className: 'account-profit-view__quota',
                                              title: $.quotaTitle(account),
                                            })}
                                          >
                                            {
                                              <div
                                                data-s-e6c9d5fe7=""
                                                className="account-profit-view__quota-values"
                                              >
                                                {
                                                  <strong data-s-e6c9d5fe7="">
                                                    {ui.text(account.quota_7d.used_percent.toFixed(1))}
                                                    {'%'}
                                                  </strong>
                                                }
                                                {
                                                  <small data-s-e6c9d5fe7="">
                                                    {ui.text(account.quota_7d.remaining_percent.toFixed(1))}
                                                    {'% '}
                                                    {ui.text($.t('admin.accounts.profit.quota7d'))}
                                                  </small>
                                                }
                                              </div>
                                            }
                                            {
                                              <span
                                                data-s-e6c9d5fe7=""
                                                className="account-profit-view__quota-track"
                                                aria-hidden="true"
                                              >
                                                {
                                                  <span
                                                    {...ui.dom({
                                                      'data-s-e6c9d5fe7': '',
                                                      style: {
                                                        width: `${Math.min(100, Math.max(0, account.quota_7d.used_percent))}%`,
                                                      },
                                                    })}
                                                  />
                                                }
                                              </span>
                                            }
                                          </div>
                                        ) : (
                                          <span data-s-e6c9d5fe7="" className="is-muted">
                                            {ui.text($.t('admin.accounts.profit.quotaUnavailable'))}
                                          </span>
                                        )}
                                      </td>
                                    ) : null}
                                    {ui.list($.visibleMetricColumns, (column) => (
                                      <td
                                        key={column.key}
                                        {...ui.dom({
                                          'data-s-e6c9d5fe7': '',
                                          className: [
                                            'account-profit-view__metric-cell',
                                            $.metricClass(column),
                                            `is-group-${column.group}`,
                                          ],
                                        })}
                                      >
                                        {ui.text($.formatMetric(account, column))}
                                      </td>
                                    ))}
                                    {
                                      <td data-s-e6c9d5fe7="">
                                        {
                                          <div data-s-e6c9d5fe7="" className="account-profit-view__actions">
                                            {
                                              <LiquidButton
                                                {...ui.props({
                                                  'data-s-e6c9d5fe7': '',
                                                  variant: 'ghost',
                                                  type: 'button',
                                                  className: 'account-profit-view__icon-action',
                                                  title: $.t('admin.accounts.profit.setSubscriptionCost'),
                                                  onClick: () => {
                                                    $.openCostEditor(account)
                                                  },
                                                })}
                                              >
                                                {
                                                  <Icon
                                                    {...ui.props({
                                                      'data-s-e6c9d5fe7': '',
                                                      name: 'edit',
                                                      size: 'xs',
                                                    })}
                                                  />
                                                }
                                              </LiquidButton>
                                            }
                                            {
                                              <LiquidButton
                                                {...ui.props({
                                                  'data-s-e6c9d5fe7': '',
                                                  variant: 'ghost',
                                                  type: 'button',
                                                  className: 'account-profit-view__detail',
                                                  onClick: () => {
                                                    $.openProfit(account)
                                                  },
                                                })}
                                              >
                                                {
                                                  <Icon
                                                    {...ui.props({
                                                      'data-s-e6c9d5fe7': '',
                                                      name: 'chart',
                                                      size: 'xs',
                                                    })}
                                                  />
                                                }{' '}
                                                {ui.text($.t('admin.accounts.viewProfit'))}
                                              </LiquidButton>
                                            }
                                          </div>
                                        }
                                      </td>
                                    }
                                  </tr>
                                ))
                              )}
                            </tbody>
                          }
                        </table>
                      }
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
            show: $.showProfit,
            account: $.selectedAccount,
            onClose: () => {
              $.showProfit = false
              $.selectedAccount = null
            },
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-e6c9d5fe7': '',
            show: $.showCostEditor,
            title: $.t('admin.accounts.profit.setSubscriptionCost'),
            width: 'narrow',
            onClose: () => {
              $.closeCostEditor()
            },
            slots: {
              footer: () => (
                <div data-s-e6c9d5fe7="" className="account-profit-view__cost-actions">
                  {$.costAccount?.subscription_cost_points != null ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-e6c9d5fe7': '',
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        disabled: $.costSaving,
                        onClick: () => {
                          $.saveCost(true)
                        },
                      })}
                    >
                      {ui.text($.t('admin.accounts.profit.clearSubscriptionCost'))}
                    </LiquidButton>
                  ) : null}
                  {<span data-s-e6c9d5fe7="" className="account-profit-view__cost-actions-spacer" />}
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-e6c9d5fe7': '',
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        disabled: $.costSaving,
                        onClick: $.closeCostEditor,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-e6c9d5fe7': '',
                        type: 'submit',
                        form: 'account-profit-cost-form',
                        className: 'btn btn-primary',
                        disabled: $.costSaving,
                      })}
                    >
                      {ui.text($.costSaving ? $.t('common.saving') : $.t('common.save'))}
                    </button>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <form
              {...ui.dom({
                'data-s-e6c9d5fe7': '',
                id: 'account-profit-cost-form',
                className: 'account-profit-view__cost-form',
                onSubmit: ui.event(['prevent'], () => {
                  $.saveCost()
                }),
              })}
            >
              {$.costAccount ? (
                <div data-s-e6c9d5fe7="" className="account-profit-view__cost-account">
                  {<strong data-s-e6c9d5fe7="">{ui.text($.costAccount.name)}</strong>}
                  {
                    <span data-s-e6c9d5fe7="">
                      {ui.text($.platformLabel($.costAccount.platform))}
                      {' · '}
                      {ui.text($.costAccount.subscription_tier || $.t('admin.accounts.profit.noTier'))}
                    </span>
                  }
                </div>
              ) : null}
              {
                <label data-s-e6c9d5fe7="" className="account-profit-view__cost-field">
                  {<span data-s-e6c9d5fe7="">{ui.text($.t('admin.accounts.profit.subscriptionCost'))}</span>}
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-e6c9d5fe7': '',
                          className: 'input',
                          type: 'number',
                          min: '0',
                          step: '0.0001',
                          placeholder: $.t('admin.accounts.profit.subscriptionCostPlaceholder'),
                          disabled: $.costSaving,
                        },
                        ui.control(
                          'input',
                          'number',
                          $.costInput,
                          ($next: any) => {
                            $.costInput = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </label>
              }
              {
                <p data-s-e6c9d5fe7="" className="input-hint">
                  {ui.text($.t('admin.accounts.profit.subscriptionCostHint'))}
                </p>
              }
              {$.costError ? (
                <p data-s-e6c9d5fe7="" className="account-profit-view__cost-error">
                  {ui.text($.costError)}
                </p>
              ) : null}
            </form>
          }
        </BaseDialog>
      }
    </AppLayout>
  )
})
