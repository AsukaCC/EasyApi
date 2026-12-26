import { computed, ref } from '@/ui/state'
import { LiquidButton } from '@/components/liquid'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { Checkbox } from '@asukacc/liquid-sc/checkbox'
import { useI18n } from '@/i18n'
import GroupBadge from './GroupBadge'
import Icon from '@/components/icons/Icon'
import type { Group, GroupPlatform } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupSelector',
  ['modelValue', 'groups', 'platform', 'searchable'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    type SelectableGroup = Group & { account_count?: number }

    const { t } = useI18n()

    interface Props {
      modelValue: string[]
      groups: SelectableGroup[]
      platform?: GroupPlatform // Optional platform filter
      searchable?: boolean | 'auto'
    }

    const props = ctx.defaults<Props>({
      searchable: 'auto',
    })
    const emit = ctx.events<{
      'update:modelValue': [value: string[]]
    }>()

    const searchText = ref('')

    const isSearchable = computed(() => {
      if (props.searchable === 'auto') return props.groups.length > 5
      return props.searchable
    })

    // Filter groups by platform if specified
    const filteredGroups = computed(() => {
      let result: SelectableGroup[] = props.groups
      if (props.platform) {
        result = result.filter((g) => g.platform === props.platform)
      }
      if (isSearchable.value && searchText.value) {
        const q = searchText.value.toLowerCase()
        result = result.filter(
          (g) => g.name.toLowerCase().includes(q) || g.description?.toLowerCase().includes(q),
        )
      }
      return result
    })

    const handleChange = (groupId: string, checked: boolean) => {
      const newValue = checked
        ? [...props.modelValue, groupId]
        : props.modelValue.filter((id) => id !== groupId)
      emit('update:modelValue', newValue)
    }

    const expanded = ref(false)
    const previewSize = 4
    return () => {
      const matches = filteredGroups.value
      const visible = expanded.value ? matches : matches.slice(0, previewSize)
      return (
        <div className="grid min-w-0 grid-cols-1 gap-1.5">
          <div className="flex flex-wrap items-center justify-between gap-1 text-sm font-medium">
            <span>{t('admin.users.groups')} <span className="text-xs text-muted-foreground">
              {t('common.selectedCount', { count: props.modelValue.length })}
            </span></span>
            {matches.length > previewSize && (
              <LiquidButton type="button" variant="ghost" size="sm" aria-expanded={expanded.value}
                onClick={() => { expanded.value = !expanded.value }}>
                {t(expanded.value ? 'common.collapse' : 'common.expand')} ({matches.length})
              </LiquidButton>
            )}
          </div>
          {isSearchable.value && (
            <InputGroup>
              <InputGroupAddon><Icon name="search" size="sm" /></InputGroupAddon>
              <InputGroupInput aria-label={t('admin.users.groups')} placeholder={t('common.searchPlaceholder')}
                value={searchText.value} onChange={event => { searchText.value = event.currentTarget.value }} />
            </InputGroup>
          )}
          <div className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,14rem),1fr))] gap-1 rounded-lg border border-border p-1.5">
            {visible.map(group => (
              <label key={group.id} className="flex min-w-0 cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 hover:bg-muted"
                title={t('admin.groups.rateAndAccounts', { rate: group.rate_multiplier, count: group.account_count || 0 })}>
                <Checkbox value={group.id} aria-label={group.name} checked={props.modelValue.includes(group.id)}
                  onCheckedChange={checked => handleChange(group.id, checked)} />
                <GroupBadge name={group.name} platform={group.platform} subscriptionType={group.subscription_type}
                  rateMultiplier={group.rate_multiplier} className="min-w-0 flex-1" />
                <span className="shrink-0 text-xs tabular-nums text-muted-foreground">{group.account_count || 0}</span>
              </label>
            ))}
            {!matches.length && (
              <span className="px-2 py-1.5 text-sm text-muted-foreground">{t('common.noGroupsAvailable')}</span>
            )}
          </div>
        </div>
      )
    }
  },
)
