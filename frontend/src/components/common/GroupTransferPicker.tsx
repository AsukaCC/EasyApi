import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed, ref } from '@/ui/state'
import type { GroupPlatform, SubscriptionType } from '@/types'
import GroupBadge from './GroupBadge'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupTransferPicker',
  ['groups', 'modelValue', 'availableLabel', 'selectedLabel', 'searchPlaceholder', 'emptyLabel'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    interface GroupTransferGroup {
      id: string
      name: string
      description: string | null
      platform: GroupPlatform
      subscription_type: SubscriptionType
      rate_multiplier: number
      effective_rate_multiplier?: number
      peak_rate_enabled: boolean
      peak_start: string
      peak_end: string
      peak_rate_multiplier: number
    }

    const props = ctx.inputs<{
      groups: GroupTransferGroup[]
      modelValue: string[]
      availableLabel: string
      selectedLabel: string
      searchPlaceholder: string
      emptyLabel: string
    }>()

    const emit = ctx.events<{
      (event: 'update:modelValue', value: string[]): void
    }>()

    const query = ref('')

    const selectedSet = computed(() => new Set(props.modelValue))
    const selectedGroups = computed(() => props.groups.filter((group) => selectedSet.value.has(group.id)))
    const filteredAvailableGroups = computed(() => {
      const normalized = query.value.trim().toLowerCase()
      return props.groups.filter((group) => {
        if (selectedSet.value.has(group.id)) return false
        if (!normalized) return true
        return (
          group.name.toLowerCase().includes(normalized) ||
          (group.description || '').toLowerCase().includes(normalized)
        )
      })
    })

    const moveToSelected = (groupID: string) => {
      if (selectedSet.value.has(groupID)) return
      emit('update:modelValue', [...props.modelValue, groupID])
    }

    const moveToAvailable = (groupID: string) => {
      emit(
        'update:modelValue',
        props.modelValue.filter((id) => id !== groupID),
      )
    }

    const $ = ui.bindings({ query, filteredAvailableGroups, moveToSelected, selectedGroups, moveToAvailable })
    return () => (
      <div className="components-common-group-transfer-picker__panel">
        {
          <div className="components-common-group-transfer-picker__panel-2">
            {
              <Icon
                {...ui.props({
                  name: 'search',
                  size: 'sm',
                  className: 'components-common-group-transfer-picker__icon',
                })}
              />
            }
            {
              <LiquidInput
                {...ui.dom(
                  {
                    type: 'search',
                    placeholder: ctx.props.searchPlaceholder,
                    className: 'components-common-group-transfer-picker__field',
                  },
                  ui.control(
                    'input',
                    'search',
                    $.query,
                    ($next: any) => {
                      $.query = $next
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
          <div className="components-common-group-transfer-picker__panel-3">
            {
              <section
                {...ui.dom({
                  className: 'components-common-group-transfer-picker__section',
                  role: 'table',
                  'aria-label': ctx.props.availableLabel,
                })}
              >
                {
                  <div className="components-common-group-transfer-picker__panel-4">
                    {
                      <span className="components-common-group-transfer-picker__text">
                        {ui.text(ctx.props.availableLabel)}
                      </span>
                    }
                    {
                      <span className="components-common-group-transfer-picker__text-2">
                        {ui.text($.filteredAvailableGroups.length)}
                      </span>
                    }
                  </div>
                }
                {
                  <div className="components-common-group-transfer-picker__panel-5">
                    {ui.list($.filteredAvailableGroups, (group) => (
                      <LiquidButton
                        key={group.id}
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          className: 'components-common-group-transfer-picker__action',
                          onClick: () => {
                            $.moveToSelected(group.id)
                          },
                        })}
                      >
                        {
                          <GroupBadge
                            {...ui.props({
                              name: group.name,
                              platform: group.platform,
                              subscriptionType: group.subscription_type,
                              rateMultiplier: group.rate_multiplier,
                              effectiveRateMultiplier: group.effective_rate_multiplier,
                              peakRateEnabled: group.peak_rate_enabled,
                              peakStart: group.peak_start,
                              peakEnd: group.peak_end,
                              peakRateMultiplier: group.peak_rate_multiplier,
                              className: 'components-common-group-transfer-picker__group-badge',
                            })}
                          />
                        }
                        {
                          <Icon
                            {...ui.props({
                              name: 'chevronRight',
                              size: 'sm',
                              className: 'components-common-group-transfer-picker__icon-2',
                            })}
                          />
                        }
                      </LiquidButton>
                    ))}
                    {$.filteredAvailableGroups.length === 0 ? (
                      <p className="components-common-group-transfer-picker__description">
                        {ui.text(ctx.props.emptyLabel)}
                      </p>
                    ) : null}
                  </div>
                }
              </section>
            }
            {
              <section
                {...ui.dom({
                  className: 'components-common-group-transfer-picker__section-2',
                  role: 'table',
                  'aria-label': ctx.props.selectedLabel,
                })}
              >
                {
                  <div className="components-common-group-transfer-picker__panel-6">
                    {
                      <span className="components-common-group-transfer-picker__text-3">
                        {ui.text(ctx.props.selectedLabel)}
                      </span>
                    }
                    {
                      <span className="components-common-group-transfer-picker__text-4">
                        {ui.text($.selectedGroups.length)}
                      </span>
                    }
                  </div>
                }
                {
                  <div className="components-common-group-transfer-picker__panel-5">
                    {ui.list($.selectedGroups, (group) => (
                      <LiquidButton
                        key={group.id}
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          className: 'components-common-group-transfer-picker__action-2',
                          onClick: () => {
                            $.moveToAvailable(group.id)
                          },
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'chevronLeft',
                              size: 'sm',
                              className: 'components-common-group-transfer-picker__icon-3',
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
                              effectiveRateMultiplier: group.effective_rate_multiplier,
                              peakRateEnabled: group.peak_rate_enabled,
                              peakStart: group.peak_start,
                              peakEnd: group.peak_end,
                              peakRateMultiplier: group.peak_rate_multiplier,
                              className: 'components-common-group-transfer-picker__group-badge',
                            })}
                          />
                        }
                      </LiquidButton>
                    ))}
                    {$.selectedGroups.length === 0 ? (
                      <p className="components-common-group-transfer-picker__description">
                        {ui.text(ctx.props.emptyLabel)}
                      </p>
                    ) : null}
                  </div>
                }
              </section>
            }
          </div>
        }
      </div>
    )
  },
)
