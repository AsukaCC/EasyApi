import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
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
    const updatePrivacyMode = (value: string | number | boolean | null) => {
      emit('update:filters', { ...props.filters, privacy_mode: value })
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
      { value: 'inactive', label: t('admin.accounts.status.inactive') },
      { value: 'error', label: t('admin.accounts.status.error') },
      { value: 'rate_limited', label: t('admin.accounts.status.rateLimited') },
      { value: 'temp_unschedulable', label: t('admin.accounts.status.tempUnschedulable') },
      { value: 'unschedulable', label: t('admin.accounts.status.unschedulable') },
    ])
    const privacyOpts = computed(() => [
      { value: '', label: t('admin.accounts.allPrivacyModes') },
      { value: '__unset__', label: t('admin.accounts.privacyUnset') },
      { value: 'training_off', label: 'Privacy' },
      { value: 'training_set_cf_blocked', label: 'CF' },
      { value: 'training_set_failed', label: 'Fail' },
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

    const $ = ui.bindings({
      t,
      pOpts,
      updatePlatform,
      tierOpts,
      loadingTiers,
      updateSubscriptionTier,
      tOpts,
      updateType,
      expiryOpts,
      updateExpiryStatus,
      sOpts,
      updateStatus,
      privacyOpts,
      updatePrivacyMode,
      gOpts,
      updateGroup,
    })
    return () => (
      <div data-s-1ad5edd21="" className="account-filters toolbar-surface">
        {
          <div data-s-1ad5edd21="" className="account-filters__search-row">
            {
              <SearchInput
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.searchQuery,
                  placeholder: $.t('admin.accounts.searchAccounts'),
                  className: 'account-filters__search',
                  onUpdateModelValue: ($event: any) => {
                    ctx.emit('update:searchQuery', $event)
                  },
                  onSearch: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
          </div>
        }
        {
          <div data-s-1ad5edd21="" className="account-filters__grid">
            {
              <Select
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.filters.platform,
                  className: 'account-filters__field',
                  options: $.pOpts,
                  onUpdateModelValue: $.updatePlatform,
                  onChange: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.filters.subscription_tier,
                  className: 'account-filters__field',
                  options: $.tierOpts,
                  disabled: $.loadingTiers,
                  onUpdateModelValue: $.updateSubscriptionTier,
                  onChange: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.filters.type,
                  className: 'account-filters__field',
                  options: $.tOpts,
                  onUpdateModelValue: $.updateType,
                  onChange: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.filters.expiry_status,
                  className: 'account-filters__field',
                  options: $.expiryOpts,
                  onUpdateModelValue: $.updateExpiryStatus,
                  onChange: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.filters.status,
                  className: 'account-filters__field',
                  options: $.sOpts,
                  onUpdateModelValue: $.updateStatus,
                  onChange: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.filters.privacy_mode,
                  className: 'account-filters__field',
                  options: $.privacyOpts,
                  onUpdateModelValue: $.updatePrivacyMode,
                  onChange: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  'data-s-1ad5edd21': '',
                  modelValue: ctx.props.filters.group,
                  className: 'account-filters__field',
                  options: $.gOpts,
                  onUpdateModelValue: $.updateGroup,
                  onChange: () => {
                    ctx.emit('change')
                  },
                })}
              />
            }
          </div>
        }
      </div>
    )
  },
)
