import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { ListFilterButton } from '@/components/layout/ListPage'
import Select from '@/components/common/Select'
import SearchInput from '@/components/common/SearchInput'
import type { AdminGroup } from '@/types'
import { accountPlatformOptions } from '@/utils/accountPlatforms'
import { adminAPI } from '@/api/admin'
import type { AccountSubscriptionTierOption } from '@/api/admin/accounts'
import './AccountTableFilters.css'

import * as ui from '@/ui/view'

export default ui.view(
  'AccountTableFilters',
  ['searchQuery', 'filters', 'groups'],
  ['onUpdateSearchQuery', 'onUpdateFilters', 'onChange'],
  [],
  (ctx) => {
    const props = ctx.inputs<{ searchQuery: string; filters: Record<string, any>; groups?: AdminGroup[] }>()
    const emit = ctx.emit
    const { t } = useI18n()
    const tiers = ref<AccountSubscriptionTierOption[]>([])
    const loadingTiers = ref(false)
    const updatePlatform = (value: string | number | boolean | null) => {
      emit('update:filters', { ...props.filters, platform: value, subscription_tier: '' })
    }
    const updateSubscriptionTier = (value: string | number | boolean | null) => {
      emit('update:filters', { ...props.filters, subscription_tier: value })
    }
    const updateType = (value: string | number | boolean | null) => {
      emit('update:filters', { ...props.filters, type: value })
    }
    const updateExpiryStatus = (value: string | number | boolean | null) => {
      emit('update:filters', { ...props.filters, expiry_status: value })
    }
    const updateStatus = (value: string | number | boolean | null) => {
      emit('update:filters', { ...props.filters, status: value })
    }
    const updateGroup = (value: string | number | boolean | null) => {
      emit('update:filters', { ...props.filters, group: value })
    }
    const pOpts = computed(() => [
      { value: '', label: t('admin.accounts.allPlatforms') },
      ...accountPlatformOptions(t),
    ])
    const tierOpts = computed(() => [
      { value: '', label: t('admin.accounts.allSubscriptionTiers') },
      ...tiers.value.map((tier) => ({
        value: tier.value,
        label: `${tier.value === '__unrecognized__' ? t('admin.accounts.subscriptionTierUnrecognized') : tier.label} (${tier.account_count})`,
      })),
    ])
    const tOpts = computed(() => [
      { value: '', label: t('admin.accounts.allTypes') },
      { value: 'oauth', label: t('admin.accounts.oauthType') },
      { value: 'apikey', label: t('admin.accounts.apiKey') },
    ])
    const expiryOpts = computed(() => [
      { value: '', label: t('admin.accounts.allExpiryStatuses') },
      { value: 'expiring', label: t('admin.accounts.expiringWithin7Days') },
      { value: 'expired', label: t('admin.accounts.expiredAccounts') },
    ])
    const sOpts = computed(() => [
      { value: '', label: t('admin.accounts.allStatus') },
      { value: 'active', label: t('admin.accounts.status.active') },
      { value: 'cooldown', label: t('admin.accounts.monitor.cooldown') },
      { value: 'inactive', label: t('admin.accounts.status.inactive') },
      { value: 'error', label: t('admin.accounts.status.error') },
      { value: 'rate_limited', label: t('admin.accounts.status.rateLimited') },
      { value: 'temp_unschedulable', label: t('admin.accounts.status.tempUnschedulable') },
      { value: 'unschedulable', label: t('admin.accounts.status.unschedulable') },
    ])
    const gOpts = computed(() => [
      { value: '', label: t('admin.accounts.allGroups') },
      { value: 'ungrouped', label: t('admin.accounts.ungroupedGroup') },
      ...(props.groups || []).map((g) => ({ value: String(g.id), label: g.name })),
    ])

    watch(
      () => props.filters.platform,
      async (platform) => {
        loadingTiers.value = true
        try {
          tiers.value = await adminAPI.accounts.listSubscriptionTiers(
            typeof platform === 'string' ? platform : '',
          )
        } catch (error) {
          tiers.value = []
          console.error('Failed to load account subscription tiers:', error)
        } finally {
          loadingTiers.value = false
        }
      },
      { immediate: true },
    )

    const expanded = ref(false)
    const extraCount = computed(() => ['platform', 'subscription_tier', 'type', 'expiry_status']
      .filter(key => Boolean(props.filters[key])).length)
    const change = () => emit('change')

    return () => (
      <div className="account-filters">
        <SearchInput modelValue={props.searchQuery} placeholder={t('admin.accounts.searchAccounts')}
          className="account-filters__search" onUpdateModelValue={value => emit('update:searchQuery', value)}
          onSearch={change} />
        <Select ariaLabel={sOpts.value[0].label} modelValue={props.filters.status}
          options={sOpts.value} onUpdateModelValue={updateStatus} onChange={change} />
        <Select ariaLabel={t('admin.accounts.allGroups')} modelValue={props.filters.group}
          options={gOpts.value} onUpdateModelValue={updateGroup} onChange={change} />
        <ListFilterButton expanded={expanded.value} count={extraCount.value} onClick={() => { expanded.value = !expanded.value }} />
        {expanded.value && (
          <div className="account-filters__extra">
            <Select ariaLabel={t('admin.accounts.allPlatforms')} modelValue={props.filters.platform}
              options={pOpts.value} onUpdateModelValue={updatePlatform} onChange={change} />
            <Select ariaLabel={t('admin.accounts.allSubscriptionTiers')} modelValue={props.filters.subscription_tier}
              options={tierOpts.value} disabled={loadingTiers.value} onUpdateModelValue={updateSubscriptionTier} onChange={change} />
            <Select ariaLabel={t('admin.accounts.allTypes')} modelValue={props.filters.type}
              options={tOpts.value} onUpdateModelValue={updateType} onChange={change} />
            <Select ariaLabel={t('admin.accounts.allExpiryStatuses')} modelValue={props.filters.expiry_status}
              options={expiryOpts.value} onUpdateModelValue={updateExpiryStatus} onChange={change} />
          </div>
        )}
      </div>
    )
  },
)
