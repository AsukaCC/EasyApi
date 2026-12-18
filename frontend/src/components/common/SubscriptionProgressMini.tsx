import { getExpirationDateRelation } from '@/utils/subscriptionQuota'
import { ref, computed, onMounted, onBeforeUnmount } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { useSubscriptionStore } from '@/stores'
import type { UserSubscription } from '@/types'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import { formatPointAmount, formatPoints } from '@/utils/format'
import { FeatureFlags, isFeatureFlagEnabled } from '@/utils/featureFlags'
import { RouterLink } from '@/router/navigation'
import './SubscriptionProgressMini.css'

import * as ui from '@/ui/view'

export default ui.view('SubscriptionProgressMini', [], [], [], (ctx) => {
  const { t } = useI18n()

  const subscriptionStore = useSubscriptionStore()

  const containerRef = ref<HTMLElement | null>(null)
  const tooltipOpen = ref(false)
  const triggerRef = ref<HTMLButtonElement | null>(null)
  const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, tooltipOpen, {
    maxWidth: 340,
    minComfortableHeight: 240,
  })

  // Use store data instead of local state
  const activeSubscriptions = computed(() => subscriptionStore.activeSubscriptions)
  const hasActiveSubscriptions = computed(() => subscriptionStore.hasActiveSubscriptions)
  // 订阅功能关闭后，即使用户仍持有后台分配的订阅，顶栏也不再露出订阅进度与「查看全部订阅」入口。
  const subscriptionFeatureEnabled = computed(() => isFeatureFlagEnabled(FeatureFlags.subscription))

  const displaySubscriptions = computed(() => {
    // Sort by most usage (highest percentage first)
    return [...activeSubscriptions.value].sort((a, b) => {
      const aMax = getMaxUsagePercentage(a)
      const bMax = getMaxUsagePercentage(b)
      return bMax - aMax
    })
  })

  type QuotaWindow = 'daily' | 'weekly' | 'monthly'

  function subscriptionUsagePoints(sub: UserSubscription, window: QuotaWindow): number {
    return sub[`${window}_usage_points`] ?? sub[`${window}_usage_usd`] ?? 0
  }

  function subscriptionLimitPoints(sub: UserSubscription, window: QuotaWindow): number | null {
    return sub.group?.[`${window}_limit_points`] ?? sub.group?.[`${window}_limit_usd`] ?? null
  }

  function getMaxUsagePercentage(sub: UserSubscription): number {
    const percentages: number[] = []
    for (const window of ['daily', 'weekly', 'monthly'] as const) {
      const limit = subscriptionLimitPoints(sub, window)
      if (limit) {
        percentages.push((subscriptionUsagePoints(sub, window) / limit) * 100)
      }
    }
    return percentages.length > 0 ? Math.max(...percentages) : 0
  }

  function isUnlimited(sub: UserSubscription): boolean {
    return (
      !subscriptionLimitPoints(sub, 'daily') &&
      !subscriptionLimitPoints(sub, 'weekly') &&
      !subscriptionLimitPoints(sub, 'monthly')
    )
  }

  function getProgressDotClass(sub: UserSubscription): string {
    // Unlimited subscriptions get a special color
    if (isUnlimited(sub)) {
      return 'status-fill--success'
    }
    const maxPercentage = getMaxUsagePercentage(sub)
    if (maxPercentage >= 90) return 'status-fill--danger'
    if (maxPercentage >= 70) return 'status-fill--warning'
    return 'status-fill--success'
  }

  function getProgressBarClass(used: number | undefined, limit: number | null | undefined): string {
    if (!limit || limit === 0) return 'status-fill--neutral'
    const percentage = ((used || 0) / limit) * 100
    if (percentage >= 90) return 'status-fill--danger'
    if (percentage >= 70) return 'status-fill--warning'
    return 'status-fill--success'
  }

  function getProgressWidth(used: number | undefined, limit: number | null | undefined): string {
    if (!limit || limit === 0) return '0%'
    const percentage = Math.min(((used || 0) / limit) * 100, 100)
    return `${percentage}%`
  }

  function formatUsage(used: number | undefined, limit: number | null | undefined): string {
    if (limit == null) return `${formatPointAmount(used)} / ∞`
    return `${formatPointAmount(used)} / ${formatPoints(limit)}`
  }

  function formatDaysRemaining(expiresAt: string): string {
    const now = new Date()
    const expires = new Date(expiresAt)
    const diff = expires.getTime() - now.getTime()
    const relation = getExpirationDateRelation(expires, now)
    if (relation === 'expired') return t('subscriptionProgress.expired')
    if (relation === 'today') return t('subscriptionProgress.expiresToday')
    if (relation === 'tomorrow') return t('subscriptionProgress.expiresTomorrow')
    const days = Math.ceil(diff / (1000 * 60 * 60 * 24))
    return t('subscriptionProgress.daysRemaining', { days })
  }

  function getDaysRemainingClass(expiresAt: string): string {
    const now = new Date()
    const expires = new Date(expiresAt)
    const diff = expires.getTime() - now.getTime()
    const days = Math.ceil(diff / (1000 * 60 * 60 * 24))
    if (days <= 3) return 'components-common-subscription-progress-mini__state'
    if (days <= 7) return 'components-common-subscription-progress-mini__state-2'
    return 'components-common-subscription-progress-mini__state-3'
  }

  function toggleTooltip() {
    tooltipOpen.value = !tooltipOpen.value
  }

  function closeTooltip() {
    tooltipOpen.value = false
  }

  function handleClickOutside(event: MouseEvent) {
    const target = event.target as Node
    if (containerRef.value?.contains(target) || panelRef.value?.contains(target)) return
    closeTooltip()
  }

  onMounted(() => {
    document.addEventListener('click', handleClickOutside)
    // Trigger initial fetch if not already loaded
    // The actual data loading is handled by App globally
    if (!subscriptionFeatureEnabled.value) return
    subscriptionStore.fetchActiveSubscriptions().catch((error) => {
      console.error('Failed to load subscriptions in SubscriptionProgressMini:', error)
    })
  })

  onBeforeUnmount(() => {
    document.removeEventListener('click', handleClickOutside)
  })

  const $ = ui.bindings({
    toggleTooltip,
    t,
    displaySubscriptions,
    getProgressDotClass,
    activeSubscriptions,
    panelStyle,
    getDaysRemainingClass,
    formatDaysRemaining,
    isUnlimited,
    getProgressBarClass,
    subscriptionUsagePoints,
    subscriptionLimitPoints,
    getProgressWidth,
    formatUsage,
    closeTooltip,
    tooltipOpen,
    hasActiveSubscriptions,
  })
  return () =>
    $.hasActiveSubscriptions ? (
      <div
        {...ui.dom({
          'data-s-aec7317f6': '',
          className: 'components-common-subscription-progress-mini__panel',
          ref: ctx.attach('containerRef', containerRef),
        })}
      >
        {
          <button
            {...ui.dom({
              'data-s-aec7317f6': '',
              ref: ctx.attach('triggerRef', triggerRef),
              onClick: $.toggleTooltip,
              className: 'components-common-subscription-progress-mini__action',
              title: $.t('subscriptionProgress.viewDetails'),
            })}
          >
            {
              <Icon
                {...ui.props({
                  'data-s-aec7317f6': '',
                  name: 'creditCard',
                  size: 'sm',
                  className: 'components-common-subscription-progress-mini__icon',
                })}
              />
            }
            {
              <div data-s-aec7317f6="" className="components-common-subscription-progress-mini__panel-2">
                {
                  <div data-s-aec7317f6="" className="components-common-subscription-progress-mini__panel-3">
                    {ui.list($.displaySubscriptions.slice(0, 3), (sub, index) => (
                      <div
                        key={index}
                        {...ui.dom({
                          'data-s-aec7317f6': '',
                          className: [
                            'components-common-subscription-progress-mini__panel-4',
                            $.getProgressDotClass(sub),
                          ],
                        })}
                      />
                    ))}
                  </div>
                }
                {
                  <span data-s-aec7317f6="" className="components-common-subscription-progress-mini__text">
                    {ui.text($.activeSubscriptions.length)}
                  </span>
                }
              </div>
            }
          </button>
        }
        {
          <ui.Portal {...ui.props({ 'data-s-aec7317f6': '', to: 'body' })}>
            {
              <ui.Transition {...ui.props({ 'data-s-aec7317f6': '', name: 'dropdown' })}>
                {$.tooltipOpen ? (
                  <div
                    {...ui.dom({
                      'data-s-aec7317f6': '',
                      ref: ctx.attach('panelRef', panelRef),
                      style: $.panelStyle,
                      className:
                        'components-common-subscription-progress-mini__panel-5 subscription-progress__popover',
                      onClick: ui.event(['stop'], () => {}),
                    })}
                  >
                    {
                      <div
                        data-s-aec7317f6=""
                        className="components-common-subscription-progress-mini__panel-6"
                      >
                        {
                          <h3
                            data-s-aec7317f6=""
                            className="components-common-subscription-progress-mini__heading"
                          >
                            {ui.text($.t('subscriptionProgress.title'))}
                          </h3>
                        }
                        {
                          <p
                            data-s-aec7317f6=""
                            className="components-common-subscription-progress-mini__description"
                          >
                            {ui.text(
                              $.t('subscriptionProgress.activeCount', {
                                count: $.activeSubscriptions.length,
                              }),
                            )}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-aec7317f6=""
                        className="components-common-subscription-progress-mini__panel-7"
                      >
                        {ui.list($.displaySubscriptions, (subscription) => (
                          <div
                            key={subscription.id}
                            data-s-aec7317f6=""
                            className="components-common-subscription-progress-mini__panel-8"
                          >
                            {
                              <div
                                data-s-aec7317f6=""
                                className="components-common-subscription-progress-mini__panel-9"
                              >
                                {
                                  <span
                                    data-s-aec7317f6=""
                                    className="components-common-subscription-progress-mini__text-2"
                                  >
                                    {ui.text(subscription.group?.name || `Group #${subscription.group_id}`)}
                                  </span>
                                }
                                {subscription.expires_at ? (
                                  <span
                                    {...ui.dom({
                                      'data-s-aec7317f6': '',
                                      className: [
                                        'components-common-subscription-progress-mini__text-3',
                                        $.getDaysRemainingClass(subscription.expires_at),
                                      ],
                                    })}
                                  >
                                    {ui.text($.formatDaysRemaining(subscription.expires_at))}
                                  </span>
                                ) : null}
                              </div>
                            }
                            {
                              <div
                                data-s-aec7317f6=""
                                className="components-common-subscription-progress-mini__panel-10"
                              >
                                {$.isUnlimited(subscription) ? (
                                  <div
                                    data-s-aec7317f6=""
                                    className="components-common-subscription-progress-mini__panel-11"
                                  >
                                    {
                                      <span
                                        data-s-aec7317f6=""
                                        className="components-common-subscription-progress-mini__text-4"
                                      >
                                        {'∞'}
                                      </span>
                                    }
                                    {
                                      <span
                                        data-s-aec7317f6=""
                                        className="components-common-subscription-progress-mini__text-5"
                                      >
                                        {ui.text($.t('subscriptionProgress.unlimited'))}
                                      </span>
                                    }
                                  </div>
                                ) : (
                                  <>
                                    {$.subscriptionLimitPoints(subscription, 'daily') ? (
                                      <div
                                        data-s-aec7317f6=""
                                        className="components-common-subscription-progress-mini__panel-12"
                                      >
                                        {
                                          <span
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__text-6"
                                          >
                                            {ui.text($.t('subscriptionProgress.daily'))}
                                          </span>
                                        }
                                        {
                                          <div
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__panel-13"
                                          >
                                            {
                                              <div
                                                {...ui.dom({
                                                  'data-s-aec7317f6': '',
                                                  className: [
                                                    'components-common-subscription-progress-mini__panel-14',
                                                    $.getProgressBarClass(
                                                      $.subscriptionUsagePoints(subscription, 'daily'),
                                                      $.subscriptionLimitPoints(subscription, 'daily'),
                                                    ),
                                                  ],
                                                  style: {
                                                    width: $.getProgressWidth(
                                                      $.subscriptionUsagePoints(subscription, 'daily'),
                                                      $.subscriptionLimitPoints(subscription, 'daily'),
                                                    ),
                                                  },
                                                })}
                                              />
                                            }
                                          </div>
                                        }
                                        {
                                          <span
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__text-7"
                                          >
                                            {ui.text(
                                              $.formatUsage(
                                                $.subscriptionUsagePoints(subscription, 'daily'),
                                                $.subscriptionLimitPoints(subscription, 'daily'),
                                              ),
                                            )}
                                          </span>
                                        }
                                      </div>
                                    ) : null}
                                    {$.subscriptionLimitPoints(subscription, 'weekly') ? (
                                      <div
                                        data-s-aec7317f6=""
                                        className="components-common-subscription-progress-mini__panel-12"
                                      >
                                        {
                                          <span
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__text-6"
                                          >
                                            {ui.text($.t('subscriptionProgress.weekly'))}
                                          </span>
                                        }
                                        {
                                          <div
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__panel-13"
                                          >
                                            {
                                              <div
                                                {...ui.dom({
                                                  'data-s-aec7317f6': '',
                                                  className: [
                                                    'components-common-subscription-progress-mini__panel-14',
                                                    $.getProgressBarClass(
                                                      $.subscriptionUsagePoints(subscription, 'weekly'),
                                                      $.subscriptionLimitPoints(subscription, 'weekly'),
                                                    ),
                                                  ],
                                                  style: {
                                                    width: $.getProgressWidth(
                                                      $.subscriptionUsagePoints(subscription, 'weekly'),
                                                      $.subscriptionLimitPoints(subscription, 'weekly'),
                                                    ),
                                                  },
                                                })}
                                              />
                                            }
                                          </div>
                                        }
                                        {
                                          <span
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__text-7"
                                          >
                                            {ui.text(
                                              $.formatUsage(
                                                $.subscriptionUsagePoints(subscription, 'weekly'),
                                                $.subscriptionLimitPoints(subscription, 'weekly'),
                                              ),
                                            )}
                                          </span>
                                        }
                                      </div>
                                    ) : null}
                                    {$.subscriptionLimitPoints(subscription, 'monthly') ? (
                                      <div
                                        data-s-aec7317f6=""
                                        className="components-common-subscription-progress-mini__panel-12"
                                      >
                                        {
                                          <span
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__text-6"
                                          >
                                            {ui.text($.t('subscriptionProgress.monthly'))}
                                          </span>
                                        }
                                        {
                                          <div
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__panel-13"
                                          >
                                            {
                                              <div
                                                {...ui.dom({
                                                  'data-s-aec7317f6': '',
                                                  className: [
                                                    'components-common-subscription-progress-mini__panel-14',
                                                    $.getProgressBarClass(
                                                      $.subscriptionUsagePoints(subscription, 'monthly'),
                                                      $.subscriptionLimitPoints(subscription, 'monthly'),
                                                    ),
                                                  ],
                                                  style: {
                                                    width: $.getProgressWidth(
                                                      $.subscriptionUsagePoints(subscription, 'monthly'),
                                                      $.subscriptionLimitPoints(subscription, 'monthly'),
                                                    ),
                                                  },
                                                })}
                                              />
                                            }
                                          </div>
                                        }
                                        {
                                          <span
                                            data-s-aec7317f6=""
                                            className="components-common-subscription-progress-mini__text-7"
                                          >
                                            {ui.text(
                                              $.formatUsage(
                                                $.subscriptionUsagePoints(subscription, 'monthly'),
                                                $.subscriptionLimitPoints(subscription, 'monthly'),
                                              ),
                                            )}
                                          </span>
                                        }
                                      </div>
                                    ) : null}
                                  </>
                                )}
                              </div>
                            }
                          </div>
                        ))}
                      </div>
                    }
                    {
                      <div
                        data-s-aec7317f6=""
                        className="components-common-subscription-progress-mini__panel-15"
                      >
                        {
                          <RouterLink
                            {...ui.props({
                              'data-s-aec7317f6': '',
                              to: '/subscriptions',
                              onClick: $.closeTooltip,
                              className: 'components-common-subscription-progress-mini__router-link',
                            })}
                          >
                            {ui.text($.t('subscriptionProgress.viewAll'))}
                          </RouterLink>
                        }
                      </div>
                    }
                  </div>
                ) : null}
              </ui.Transition>
            }
          </ui.Portal>
        }
      </div>
    ) : null
})
