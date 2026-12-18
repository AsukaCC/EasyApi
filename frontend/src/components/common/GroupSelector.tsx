import { computed, ref } from '@/ui/state'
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

    const $ = ui.bindings({ t, searchText, isSearchable, filteredGroups, handleChange })
    return () => (
      <div>
        {
          <label className="input-label">
            {ui.text($.t('admin.users.groups'))}{' '}
            {
              <span className="components-common-group-selector__text">
                {ui.text(
                  $.t('common.selectedCount', {
                    count: ctx.props.modelValue.length,
                  }),
                )}
              </span>
            }
          </label>
        }
        {$.isSearchable ? (
          <div className="components-common-group-selector__panel">
            {
              <Icon
                {...ui.props({
                  name: 'search',
                  size: 'sm',
                  className: 'components-common-group-selector__icon',
                })}
              />
            }
            {
              <input
                {...ui.dom(
                  {
                    type: 'text',
                    placeholder: $.t('common.searchPlaceholder'),
                    className: 'components-common-group-selector__field',
                  },
                  ui.control(
                    'input',
                    'text',
                    $.searchText,
                    ($next: any) => {
                      $.searchText = $next
                    },
                    [],
                    undefined,
                  ),
                )}
              />
            }
          </div>
        ) : null}
        {
          <div
            {...ui.dom({
              className: [
                'components-common-group-selector__panel-3',
                $.isSearchable
                  ? 'components-common-group-selector__panel-4'
                  : 'components-common-group-selector__panel-5',
              ],
            })}
          >
            {ui.list($.filteredGroups, (group) => (
              <label
                key={group.id}
                {...ui.dom({
                  className: 'components-common-group-selector__label',
                  title: $.t('admin.groups.rateAndAccounts', {
                    rate: group.rate_multiplier,
                    count: group.account_count || 0,
                  }),
                })}
              >
                {
                  <input
                    {...ui.dom({
                      type: 'checkbox',
                      value: group.id,
                      checked: ctx.props.modelValue.includes(group.id),
                      onNativeChange: ($event: any) => {
                        $.handleChange(group.id, ($event.target as HTMLInputElement).checked)
                      },
                      className: 'components-common-group-selector__field-2',
                    })}
                  />
                }
                {
                  <GroupBadge
                    {...ui.props({
                      name: group.name,
                      platform: group.platform,
                      subscriptionType: group.subscription_type,
                      rateMultiplier: group.rate_multiplier,
                      className: 'components-common-group-selector__group-badge',
                    })}
                  />
                }
                {
                  <span className="components-common-group-selector__text-2">
                    {ui.text(group.account_count || 0)}
                  </span>
                }
              </label>
            ))}
            {$.filteredGroups.length === 0 ? (
              <div className="components-common-group-selector__panel-2">
                {ui.text($.t('common.noGroupsAvailable'))}
              </div>
            ) : null}
          </div>
        }
      </div>
    )
  },
)
