import { LiquidButton } from '@/components/liquid'
import { ref, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import GroupBadge from '@/components/common/GroupBadge'
import type { Group } from '@/types'

import * as ui from '@/ui/view'

export default ui.view('AccountGroupsCell', ['groups', 'maxDisplay'], [], [], (ctx) => {
  interface Props {
    groups: Group[] | null | undefined
    maxDisplay?: number
  }

  const props = ctx.defaults<Props>({
    maxDisplay: 4,
  })

  const { t } = useI18n()

  const moreButtonRef = ref<HTMLElement | null>(null)
  const popoverRef = ref<HTMLElement | null>(null)
  const showPopover = ref(false)

  // 显示的分组（最多显示 maxDisplay 个）
  const displayGroups = computed(() => {
    if (!props.groups) return []
    if (props.groups.length <= props.maxDisplay) {
      return props.groups
    }
    // 留一个位置给 +N 按钮
    return props.groups.slice(0, props.maxDisplay - 1)
  })

  // 隐藏的数量
  const hiddenCount = computed(() => {
    if (!props.groups) return 0
    if (props.groups.length <= props.maxDisplay) return 0
    return props.groups.length - (props.maxDisplay - 1)
  })

  // Popover 位置样式
  const popoverStyle = computed(() => {
    if (!moreButtonRef.value) return {}
    const rect = moreButtonRef.value.getBoundingClientRect()
    const viewportHeight = window.innerHeight
    const viewportWidth = window.innerWidth

    let top = rect.bottom + 8
    let left = rect.left

    // 如果下方空间不足，显示在上方
    if (top + 280 > viewportHeight) {
      top = Math.max(8, rect.top - 280)
    }

    // 如果右侧空间不足，向左偏移
    if (left + 384 > viewportWidth) {
      left = Math.max(8, viewportWidth - 392)
    }

    return {
      top: `${top}px`,
      left: `${left}px`,
    }
  })

  // 关闭 popover 的键盘事件
  const handleKeydown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      showPopover.value = false
    }
  }

  onMounted(() => {
    window.addEventListener('keydown', handleKeydown)
  })

  onUnmounted(() => {
    window.removeEventListener('keydown', handleKeydown)
  })

  const $ = ui.bindings({ displayGroups, showPopover, hiddenCount, popoverStyle, t })
  return () =>
    ctx.props.groups && ctx.props.groups.length > 0 ? (
      <div className="components-account-account-groups-cell__panel">
        {
          <div className="components-account-account-groups-cell__panel-2">
            {ui.list($.displayGroups, (group) => (
              <GroupBadge
                key={group.id}
                {...ui.props({
                  name: group.name,
                  platform: group.platform,
                  subscriptionType: group.subscription_type,
                  rateMultiplier: group.rate_multiplier,
                  showRate: false,
                  className: 'components-account-account-groups-cell__group-badge',
                })}
              />
            ))}
            {$.hiddenCount > 0 ? (
              <button
                {...ui.dom({
                  ref: ctx.attach('moreButtonRef', moreButtonRef),
                  onClick: ui.event(['stop'], () => {
                    $.showPopover = !$.showPopover
                  }),
                  className: 'components-account-account-groups-cell__action',
                })}
              >
                {
                  <span>
                    {'+'}
                    {ui.text($.hiddenCount)}
                  </span>
                }
              </button>
            ) : null}
          </div>
        }
        {
          <ui.Portal {...ui.props({ to: 'body' })}>
            {
              <ui.Transition
                {...ui.props({
                  enterActiveClass: 'components-account-account-groups-cell__state',
                  enterFromClass: 'components-account-account-groups-cell__state-2',
                  enterToClass: 'components-account-account-groups-cell__state-3',
                  leaveActiveClass: 'components-account-account-groups-cell__state-4',
                  leaveFromClass: 'components-account-account-groups-cell__state-3',
                  leaveToClass: 'components-account-account-groups-cell__state-2',
                })}
              >
                {$.showPopover ? (
                  <div
                    {...ui.dom({
                      ref: ctx.attach('popoverRef', popoverRef),
                      className: 'components-account-account-groups-cell__panel-3',
                      style: $.popoverStyle,
                    })}
                  >
                    {
                      <div className="components-account-account-groups-cell__panel-4">
                        {
                          <span className="components-account-account-groups-cell__text">
                            {ui.text(
                              $.t('admin.accounts.groupCountTotal', {
                                count: ctx.props.groups.length,
                              }),
                            )}
                          </span>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              onClick: () => {
                                $.showPopover = false
                              },
                              className: 'components-account-account-groups-cell__action-2',
                            })}
                          >
                            {
                              <svg
                                {...ui.dom({
                                  className: 'components-account-account-groups-cell__icon',
                                  fill: 'none',
                                  viewBox: '0 0 24 24',
                                  stroke: 'currentColor',
                                  strokeWidth: '2',
                                })}
                              >
                                {
                                  <path
                                    strokeLinecap="round"
                                    strokeLinejoin="round"
                                    d="M6 18L18 6M6 6l12 12"
                                  />
                                }
                              </svg>
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-account-groups-cell__panel-5">
                        {ui.list(ctx.props.groups, (group) => (
                          <GroupBadge
                            key={group.id}
                            {...ui.props({
                              name: group.name,
                              platform: group.platform,
                              subscriptionType: group.subscription_type,
                              rateMultiplier: group.rate_multiplier,
                              showRate: false,
                            })}
                          />
                        ))}
                      </div>
                    }
                  </div>
                ) : null}
              </ui.Transition>
            }
          </ui.Portal>
        }
        {$.showPopover ? (
          <div
            {...ui.dom({
              className: 'components-account-account-groups-cell__panel-6',
              onClick: () => {
                $.showPopover = false
              },
            })}
          />
        ) : null}
      </div>
    ) : (
      <span className="components-account-account-groups-cell__text-2">{'-'}</span>
    )
})
