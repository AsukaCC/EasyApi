import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, ref, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useSubscriptionStore } from '@/stores/subscriptions'
import subscriptionsAPI from '@/api/subscriptions'
import type { PendingSubscription, UserSubscription } from '@/types'
import AppLayout from '@/components/layout/AppLayout'
import PaymentView from '@/views/user/PaymentView'
import Icon from '@/components/icons/Icon'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import { formatDateTimeToMinute, formatPointAmount, formatPoints } from '@/utils/format'
import { hasPeakRate, formatPeakRateWindow, serverTimezoneLabel } from '@/utils/peak-rate'
import {
  platformBorderClass,
  platformBadgeClass,
  platformButtonClass,
  platformLabel,
} from '@/utils/platformColors'
import {
  getExpirationDateRelation,
  getRemainingDurationParts,
  isOneTimeDailyQuota,
  type RemainingDurationParts,
} from '@/utils/subscriptionQuota'
import './SubscriptionsView.css'

import * as ui from '@/ui/view'

export default ui.view('SubscriptionsView', [], [], [], (ctx) => {
  function platformAccentDotClass(p: string): string {
    switch (p) {
      case 'anthropic':
        return 'status-fill--warning'
      case 'openai':
        return 'status-fill--success'
      default:
        return 'status-fill--neutral'
    }
  }

  const { t } = useI18n()
  const appStore = useAppStore()
  const subscriptionStore = useSubscriptionStore()

  const paymentViewRef = handleRef<React.ComponentRef<typeof PaymentView> | null>(null)
  const subscriptions = ref<UserSubscription[]>([])
  const pendingSubscriptions = ref<PendingSubscription[]>([])
  const loading = ref(true)
  const activating = ref(false)
  const selectedPending = ref<PendingSubscription | null>(null)
  const showActivationConfirm = computed(() => selectedPending.value !== null)
  const selectedResetCardSubscription = ref<UserSubscription | null>(null)
  const resettingCard = ref(false)
  const showResetCardConfirm = computed(() => selectedResetCardSubscription.value !== null)
  const paymentEnabled = computed(() => appStore.cachedPublicSettings?.payment_enabled === true)

  function handleRenewSubscription(subscription: UserSubscription) {
    if (paymentViewRef.value) {
      paymentViewRef.value.openRenewalForGroup(subscription.group_id)
    }
  }

  type PointQuotaWindow = 'daily' | 'weekly' | 'monthly'

  function subscriptionUsagePoints(subscription: UserSubscription, window: PointQuotaWindow): number {
    return subscription[`${window}_usage_points`] ?? subscription[`${window}_usage_usd`] ?? 0
  }

  function subscriptionLimitPoints(subscription: UserSubscription, window: PointQuotaWindow): number | null {
    return (
      subscription.group?.[`${window}_limit_points`] ?? subscription.group?.[`${window}_limit_usd`] ?? null
    )
  }

  function canUseResetCard(subscription: UserSubscription): boolean {
    const weeklyLimit = subscriptionLimitPoints(subscription, 'weekly')
    return (
      subscription.status === 'active' &&
      subscription.group?.status === 'active' &&
      weeklyLimit != null &&
      weeklyLimit > 0
    )
  }

  function formatPointRange(used: number, limit: number | null): string {
    return limit == null
      ? `${formatPointAmount(used)} / —`
      : `${formatPointAmount(used)} / ${formatPoints(limit)}`
  }

  function subscriptionHasPeakRate(subscription: UserSubscription): boolean {
    return hasPeakRate(subscription.group)
  }

  function subscriptionPeakRateLabel(subscription: UserSubscription): string {
    return formatPeakRateWindow(
      subscription.group,
      serverTimezoneLabel(appStore.cachedPublicSettings?.server_utc_offset),
    )
  }

  async function loadSubscriptions() {
    try {
      loading.value = true
      const [current, pending] = await Promise.all([
        subscriptionsAPI.getMySubscriptions(),
        subscriptionsAPI.getPendingSubscriptions(),
      ])
      subscriptions.value = current
      pendingSubscriptions.value = pending
    } catch (error) {
      console.error('Failed to load subscriptions:', error)
      appStore.showError(t('userSubscriptions.failedToLoad'))
    } finally {
      loading.value = false
    }
  }

  function openActivationConfirm(pending: PendingSubscription) {
    selectedPending.value = pending
  }

  function closeActivationConfirm() {
    if (!activating.value) selectedPending.value = null
  }

  const activationConfirmMessage = computed(() => {
    if (!selectedPending.value) return ''
    const blockers = subscriptions.value.filter(
      (subscription) =>
        (subscription.status === 'active' || subscription.status === 'suspended') &&
        subscription.group?.platform === selectedPending.value?.platform,
    )
    const names = blockers.map((subscription) => subscription.group?.name || `#${subscription.id}`).join('、')
    return t('userSubscriptions.activateNowWarning', {
      subscriptions: names || t('userSubscriptions.currentPlatformSubscription'),
      days: selectedPending.value.validity_days,
    })
  })

  async function activatePendingNow() {
    if (!selectedPending.value || activating.value) return
    activating.value = true
    try {
      await subscriptionsAPI.activatePendingNow(selectedPending.value.id)
      appStore.showSuccess(t('userSubscriptions.activateNowSuccess'))
      selectedPending.value = null
      subscriptionStore.invalidateCache()
      await Promise.all([
        loadSubscriptions(),
        subscriptionStore.fetchActiveSubscriptions(true),
        subscriptionStore.fetchPendingSubscriptions(true),
      ])
    } catch (error) {
      console.error('Failed to activate pending subscription:', error)
      appStore.showError(t('userSubscriptions.activateNowFailed'))
    } finally {
      activating.value = false
    }
  }

  function openResetCardConfirm(subscription: UserSubscription) {
    if ((subscription.reset_cards?.available_count ?? 0) <= 0) return
    selectedResetCardSubscription.value = subscription
  }

  function closeResetCardConfirm() {
    if (!resettingCard.value) selectedResetCardSubscription.value = null
  }

  const resetCardConfirmMessage = computed(() => {
    const subscription = selectedResetCardSubscription.value
    if (!subscription) return ''
    return t('userSubscriptions.resetCards.confirmMessage', {
      available: subscription.reset_cards?.available_count ?? 0,
      group: subscription.group?.name || `#${subscription.group_id}`,
    })
  })

  async function consumeResetCard() {
    const subscription = selectedResetCardSubscription.value
    if (!subscription || resettingCard.value) return
    resettingCard.value = true
    try {
      await subscriptionsAPI.consumeResetCard(subscription.id)
      appStore.showSuccess(t('userSubscriptions.resetCards.success'))
      selectedResetCardSubscription.value = null
      subscriptionStore.invalidateCache()
      await Promise.all([loadSubscriptions(), subscriptionStore.fetchActiveSubscriptions(true)])
    } catch (error) {
      console.error('Failed to consume reset card:', error)
      appStore.showError(t('userSubscriptions.resetCards.failed'))
    } finally {
      resettingCard.value = false
    }
  }

  function getProgressWidth(used: number | undefined, limit: number | null | undefined): string {
    if (!limit || limit === 0) return '0%'
    const percentage = Math.min(((used || 0) / limit) * 100, 100)
    return `${percentage}%`
  }

  function getProgressBarClass(used: number | undefined, limit: number | null | undefined): string {
    if (!limit || limit === 0) return 'status-fill--neutral'
    const percentage = ((used || 0) / limit) * 100
    if (percentage >= 90) return 'status-fill--danger'
    if (percentage >= 70) return 'status-fill--warning'
    return 'status-fill--success'
  }

  function formatExpirationDate(expiresAt: string): string {
    const now = new Date()
    const expires = new Date(expiresAt)
    const diff = expires.getTime() - now.getTime()
    const days = Math.ceil(diff / (1000 * 60 * 60 * 24))
    const relation = getExpirationDateRelation(expires, now)

    if (relation === null) return ''

    if (relation === 'expired') {
      return t('userSubscriptions.status.expired')
    }

    const dateStr = formatDateTimeToMinute(expires)

    if (relation === 'today') {
      return `${dateStr} (${t('common.today')})`
    }
    if (relation === 'tomorrow') {
      return `${dateStr} (${t('common.tomorrow')})`
    }

    return t('userSubscriptions.daysRemaining', { days }) + ` (${dateStr})`
  }

  function getExpirationClass(expiresAt: string): string {
    const now = new Date()
    const expires = new Date(expiresAt)
    const diff = expires.getTime() - now.getTime()
    const days = Math.ceil(diff / (1000 * 60 * 60 * 24))

    if (diff <= 0) return 'views-user-subscriptions-view__state'
    if (days <= 3) return 'views-user-subscriptions-view__state-2'
    if (days <= 7) return 'views-user-subscriptions-view__state-3'
    return 'views-user-subscriptions-view__text-2'
  }

  function formatDurationParts(parts: RemainingDurationParts): string {
    if (parts.days > 0) {
      return `${parts.days}d ${parts.hours}h`
    }

    if (parts.hours > 0) {
      return `${parts.hours}h ${parts.minutes}m`
    }

    return `${parts.minutes}m`
  }

  function formatDailyUsageWindow(subscription: UserSubscription): string {
    if (isOneTimeDailyQuota(subscription) && subscription.expires_at) {
      const parts = getRemainingDurationParts(subscription.expires_at)
      if (!parts) return t('userSubscriptions.windowNotActive')
      return t('userSubscriptions.quotaEndsIn', { time: formatDurationParts(parts) })
    }

    return t('userSubscriptions.resetIn', {
      time: formatResetTime(subscription.daily_window_start, 24),
    })
  }

  function formatResetTime(windowStart: string | null, windowHours: number): string {
    if (!windowStart) return t('userSubscriptions.windowNotActive')

    const start = new Date(windowStart)
    const end = new Date(start.getTime() + windowHours * 60 * 60 * 1000)
    const parts = getRemainingDurationParts(end)

    return parts ? formatDurationParts(parts) : t('userSubscriptions.windowNotActive')
  }

  onMounted(() => {
    loadSubscriptions()
  })

  const $ = ui.bindings({
    t,
    loading,
    subscriptions,
    platformBorderClass,
    platformAccentDotClass,
    platformBadgeClass,
    platformLabel,
    subscriptionPeakRateLabel,
    subscriptionHasPeakRate,
    platformButtonClass,
    handleRenewSubscription,
    paymentEnabled,
    getExpirationClass,
    formatExpirationDate,
    formatPointRange,
    subscriptionUsagePoints,
    subscriptionLimitPoints,
    getProgressBarClass,
    getProgressWidth,
    formatDailyUsageWindow,
    formatResetTime,
    resettingCard,
    canUseResetCard,
    openResetCardConfirm,
    formatDateTimeToMinute,
    pendingSubscriptions,
    openActivationConfirm,
    loadSubscriptions,
    showActivationConfirm,
    activationConfirmMessage,
    activatePendingNow,
    closeActivationConfirm,
    showResetCardConfirm,
    resetCardConfirmMessage,
    consumeResetCard,
    closeResetCardConfirm,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-33af2fe1f': '' })}>
      {
        <div data-s-33af2fe1f="" className="page-stack">
          {
            <section data-s-33af2fe1f="">
              {
                <h2 data-s-33af2fe1f="" className="views-user-subscriptions-view__heading">
                  {ui.text($.t('userSubscriptions.currentSubscriptions'))}
                </h2>
              }
              {$.loading ? (
                <LoadingState {...ui.props({ 'data-s-33af2fe1f': '', variant: 'page' })} />
              ) : $.subscriptions.length === 0 ? (
                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-4 card">
                  {
                    <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-5">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-33af2fe1f': '',
                            name: 'creditCard',
                            size: 'xl',
                            className: 'views-user-subscriptions-view__icon',
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <h3 data-s-33af2fe1f="" className="views-user-subscriptions-view__heading">
                      {ui.text($.t('userSubscriptions.noActiveSubscriptions'))}
                    </h3>
                  }
                  {
                    <p data-s-33af2fe1f="" className="views-user-subscriptions-view__description">
                      {ui.text($.t('userSubscriptions.noActiveSubscriptionsDesc'))}
                    </p>
                  }
                </div>
              ) : (
                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-6">
                  {ui.list($.subscriptions, (subscription) => (
                    <div
                      key={subscription.id}
                      {...ui.dom({
                        'data-s-33af2fe1f': '',
                        className: [
                          'views-user-subscriptions-view__panel-7 card card-hover',
                          $.platformBorderClass(subscription.group?.platform || ''),
                        ],
                      })}
                    >
                      {
                        <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-8">
                          {
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-9">
                              {
                                <div
                                  {...ui.dom({
                                    'data-s-33af2fe1f': '',
                                    className: [
                                      'views-user-subscriptions-view__panel-19',
                                      $.platformAccentDotClass(subscription.group?.platform || ''),
                                    ],
                                  })}
                                />
                              }
                              {
                                <div data-s-33af2fe1f="">
                                  {
                                    <div
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__panel-10"
                                    >
                                      {
                                        <h3
                                          data-s-33af2fe1f=""
                                          className="views-user-subscriptions-view__heading-2"
                                        >
                                          {ui.text(
                                            subscription.group?.name || `Group #${subscription.group_id}`,
                                          )}
                                        </h3>
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-33af2fe1f': '',
                                            className: [
                                              'views-user-subscriptions-view__text-6',
                                              $.platformBadgeClass(subscription.group?.platform || ''),
                                            ],
                                          })}
                                        >
                                          {ui.text($.platformLabel(subscription.group?.platform || ''))}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {subscription.group?.description ? (
                                    <p
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__description-2"
                                    >
                                      {ui.text(subscription.group.description)}
                                    </p>
                                  ) : null}
                                  {
                                    <div
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__panel-11"
                                    >
                                      {
                                        <span data-s-33af2fe1f="">
                                          {ui.text($.t('payment.planCard.rate'))}
                                          {': ×'}
                                          {ui.text(subscription.group?.rate_multiplier ?? 1)}
                                        </span>
                                      }
                                      {$.subscriptionHasPeakRate(subscription) ? (
                                        <span
                                          data-s-33af2fe1f=""
                                          className="views-user-subscriptions-view__text"
                                        >
                                          {ui.text($.t('payment.planCard.peakRate'))}
                                          {': '}
                                          {ui.text($.subscriptionPeakRateLabel(subscription))}
                                        </span>
                                      ) : null}
                                    </div>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-10">
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-33af2fe1f': '',
                                    className: [
                                      'views-user-subscriptions-view__text-7',
                                      subscription.status === 'active'
                                        ? 'views-user-subscriptions-view__text-9'
                                        : subscription.status === 'expired'
                                          ? 'views-user-subscriptions-view__text-10'
                                          : 'views-user-subscriptions-view__text-11',
                                    ],
                                  })}
                                >
                                  {ui.text($.t(`userSubscriptions.status.${subscription.status}`))}
                                </span>
                              }
                              {subscription.status === 'active' && $.paymentEnabled ? (
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-33af2fe1f': '',
                                    variant: 'ghost',
                                    className: [
                                      'views-user-subscriptions-view__action',
                                      $.platformButtonClass(subscription.group?.platform || ''),
                                    ],
                                    onClick: () => {
                                      $.handleRenewSubscription(subscription)
                                    },
                                  })}
                                >
                                  {ui.text($.t('payment.renewNow'))}
                                </LiquidButton>
                              ) : null}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-12">
                          {subscription.expires_at ? (
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-13">
                              {
                                <span
                                  data-s-33af2fe1f=""
                                  className="views-user-subscriptions-view__description"
                                >
                                  {ui.text($.t('userSubscriptions.expires'))}
                                </span>
                              }
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-33af2fe1f': '',
                                    className: $.getExpirationClass(subscription.expires_at),
                                  })}
                                >
                                  {ui.text($.formatExpirationDate(subscription.expires_at))}
                                </span>
                              }
                            </div>
                          ) : (
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-13">
                              {
                                <span
                                  data-s-33af2fe1f=""
                                  className="views-user-subscriptions-view__description"
                                >
                                  {ui.text($.t('userSubscriptions.expires'))}
                                </span>
                              }
                              {
                                <span data-s-33af2fe1f="" className="views-user-subscriptions-view__text-2">
                                  {ui.text($.t('userSubscriptions.noExpiration'))}
                                </span>
                              }
                            </div>
                          )}
                          {$.subscriptionLimitPoints(subscription, 'daily') ? (
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-14">
                              {
                                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-15">
                                  {
                                    <span
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__text-3"
                                    >
                                      {ui.text($.t('userSubscriptions.daily'))}
                                    </span>
                                  }
                                  {
                                    <span
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__text-4"
                                    >
                                      {ui.text(
                                        $.formatPointRange(
                                          $.subscriptionUsagePoints(subscription, 'daily'),
                                          $.subscriptionLimitPoints(subscription, 'daily'),
                                        ),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-16">
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-33af2fe1f': '',
                                        className: [
                                          'views-user-subscriptions-view__panel-17',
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
                              {subscription.daily_window_start ? (
                                <p
                                  data-s-33af2fe1f=""
                                  className="views-user-subscriptions-view__description-3"
                                >
                                  {ui.text($.formatDailyUsageWindow(subscription))}
                                </p>
                              ) : null}
                            </div>
                          ) : null}
                          {$.subscriptionLimitPoints(subscription, 'weekly') ? (
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-14">
                              {
                                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-15">
                                  {
                                    <span
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__text-3"
                                    >
                                      {ui.text($.t('userSubscriptions.weekly'))}
                                    </span>
                                  }
                                  {
                                    <span
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__text-4"
                                    >
                                      {ui.text(
                                        $.formatPointRange(
                                          $.subscriptionUsagePoints(subscription, 'weekly'),
                                          $.subscriptionLimitPoints(subscription, 'weekly'),
                                        ),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-16">
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-33af2fe1f': '',
                                        className: [
                                          'views-user-subscriptions-view__panel-17',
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
                              {subscription.weekly_window_start ? (
                                <p
                                  data-s-33af2fe1f=""
                                  className="views-user-subscriptions-view__description-3"
                                >
                                  {ui.text(
                                    $.t('userSubscriptions.resetIn', {
                                      time: $.formatResetTime(subscription.weekly_window_start, 168),
                                    }),
                                  )}
                                </p>
                              ) : null}
                            </div>
                          ) : null}
                          {
                            <div data-s-33af2fe1f="" className="subscription-reset-cards">
                              {
                                <div data-s-33af2fe1f="" className="subscription-reset-cards__header">
                                  {
                                    <div data-s-33af2fe1f="">
                                      {
                                        <span
                                          data-s-33af2fe1f=""
                                          className="views-user-subscriptions-view__text-3"
                                        >
                                          {ui.text($.t('userSubscriptions.resetCards.title'))}
                                        </span>
                                      }
                                      {
                                        <p
                                          data-s-33af2fe1f=""
                                          className="views-user-subscriptions-view__description-3"
                                        >
                                          {ui.text(
                                            $.t('userSubscriptions.resetCards.summary', {
                                              available: subscription.reset_cards?.available_count ?? 0,
                                              expired: subscription.reset_cards?.expired_count ?? 0,
                                            }),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-33af2fe1f': '',
                                        variant: 'outline',
                                        size: 'sm',
                                        type: 'button',
                                        className: 'btn btn-secondary btn-sm',
                                        disabled:
                                          $.resettingCard ||
                                          !$.canUseResetCard(subscription) ||
                                          (subscription.reset_cards?.available_count ?? 0) <= 0,
                                        onClick: () => {
                                          $.openResetCardConfirm(subscription)
                                        },
                                      })}
                                    >
                                      {ui.text($.t('userSubscriptions.resetCards.use'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                              {subscription.reset_cards?.next_expiry_at ? (
                                <div data-s-33af2fe1f="" className="subscription-reset-cards__expiry">
                                  {ui.text(
                                    $.t('userSubscriptions.resetCards.nextExpiry', {
                                      time: $.formatDateTimeToMinute(subscription.reset_cards.next_expiry_at),
                                    }),
                                  )}
                                </div>
                              ) : null}
                              {subscription.reset_cards?.expiry_breakdown?.length ? (
                                <ul data-s-33af2fe1f="" className="subscription-reset-cards__breakdown">
                                  {ui.list(subscription.reset_cards.expiry_breakdown, (batch) => (
                                    <li key={batch.expires_at} data-s-33af2fe1f="">
                                      {ui.text(
                                        $.t('userSubscriptions.resetCards.batch', {
                                          count: batch.count,
                                          time: $.formatDateTimeToMinute(batch.expires_at),
                                        }),
                                      )}
                                    </li>
                                  ))}
                                </ul>
                              ) : null}
                            </div>
                          }
                          {$.subscriptionLimitPoints(subscription, 'monthly') ? (
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-14">
                              {
                                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-15">
                                  {
                                    <span
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__text-3"
                                    >
                                      {ui.text($.t('userSubscriptions.monthly'))}
                                    </span>
                                  }
                                  {
                                    <span
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__text-4"
                                    >
                                      {ui.text(
                                        $.formatPointRange(
                                          $.subscriptionUsagePoints(subscription, 'monthly'),
                                          $.subscriptionLimitPoints(subscription, 'monthly'),
                                        ),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-16">
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-33af2fe1f': '',
                                        className: [
                                          'views-user-subscriptions-view__panel-17',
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
                              {subscription.monthly_window_start ? (
                                <p
                                  data-s-33af2fe1f=""
                                  className="views-user-subscriptions-view__description-3"
                                >
                                  {ui.text(
                                    $.t('userSubscriptions.resetIn', {
                                      time: $.formatResetTime(subscription.monthly_window_start, 720),
                                    }),
                                  )}
                                </p>
                              ) : null}
                            </div>
                          ) : null}
                          {!$.subscriptionLimitPoints(subscription, 'daily') &&
                          !$.subscriptionLimitPoints(subscription, 'weekly') &&
                          !$.subscriptionLimitPoints(subscription, 'monthly') ? (
                            <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-18">
                              {
                                <div data-s-33af2fe1f="" className="views-user-subscriptions-view__panel-9">
                                  {
                                    <span
                                      data-s-33af2fe1f=""
                                      className="views-user-subscriptions-view__text-5"
                                    >
                                      {'∞'}
                                    </span>
                                  }
                                  {
                                    <div data-s-33af2fe1f="">
                                      {
                                        <p
                                          data-s-33af2fe1f=""
                                          className="views-user-subscriptions-view__description-4"
                                        >
                                          {ui.text($.t('userSubscriptions.unlimited'))}
                                        </p>
                                      }
                                      {
                                        <p
                                          data-s-33af2fe1f=""
                                          className="views-user-subscriptions-view__description-5"
                                        >
                                          {ui.text($.t('userSubscriptions.unlimitedDesc'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  ))}
                </div>
              )}
            </section>
          }
          {$.pendingSubscriptions.length > 0 ? (
            <section data-s-33af2fe1f="" className="pending-subscriptions">
              {
                <h2 data-s-33af2fe1f="" className="views-user-subscriptions-view__heading">
                  {ui.text($.t('userSubscriptions.pendingSubscriptions'))}
                </h2>
              }
              {
                <div data-s-33af2fe1f="" className="pending-subscriptions__grid">
                  {ui.list($.pendingSubscriptions, (pending) => (
                    <article
                      key={pending.id}
                      {...ui.dom({
                        'data-s-33af2fe1f': '',
                        className: ['pending-sub-card card', $.platformBorderClass(pending.platform)],
                      })}
                    >
                      {
                        <div data-s-33af2fe1f="" className="pending-sub-card__header">
                          {
                            <div data-s-33af2fe1f="">
                              {
                                <div data-s-33af2fe1f="" className="pending-sub-card__title-row">
                                  {
                                    <h3 data-s-33af2fe1f="" className="pending-sub-card__title">
                                      {ui.text(pending.group?.name || `Group #${pending.group_id}`)}
                                    </h3>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-33af2fe1f': '',
                                        className: ['badge', $.platformBadgeClass(pending.platform)],
                                      })}
                                    >
                                      {ui.text($.platformLabel(pending.platform))}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <p data-s-33af2fe1f="" className="pending-sub-card__description">
                                  {ui.text(
                                    $.t('userSubscriptions.fullValidity', {
                                      days: pending.validity_days,
                                    }),
                                  )}
                                </p>
                              }
                            </div>
                          }
                          {
                            <span data-s-33af2fe1f="" className="badge badge-warning">
                              {ui.text($.t('userSubscriptions.status.pending'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <dl data-s-33af2fe1f="" className="pending-sub-card__details">
                          {
                            <div data-s-33af2fe1f="">
                              {
                                <dt data-s-33af2fe1f="">
                                  {ui.text($.t('userSubscriptions.expectedActivation'))}
                                </dt>
                              }
                              {
                                <dd data-s-33af2fe1f="">
                                  {ui.text(
                                    pending.expected_activation_at
                                      ? $.formatDateTimeToMinute(pending.expected_activation_at)
                                      : $.t('common.unknown'),
                                  )}
                                </dd>
                              }
                            </div>
                          }
                          {
                            <div data-s-33af2fe1f="">
                              {<dt data-s-33af2fe1f="">{ui.text($.t('userSubscriptions.source'))}</dt>}
                              {
                                <dd data-s-33af2fe1f="">
                                  {ui.text(
                                    $.t(
                                      `userSubscriptions.sources.${pending.source_type}`,
                                      pending.source_type,
                                    ),
                                  )}
                                </dd>
                              }
                            </div>
                          }
                        </dl>
                      }
                      {pending.last_error ? (
                        <p data-s-33af2fe1f="" className="pending-sub-card__error">
                          {ui.text(pending.last_error)}
                        </p>
                      ) : null}
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-33af2fe1f': '',
                            variant: 'destructive',
                            type: 'button',
                            className: 'btn btn-danger pending-sub-card__activate',
                            onClick: () => {
                              $.openActivationConfirm(pending)
                            },
                          })}
                        >
                          {ui.text($.t('userSubscriptions.activateNow'))}
                        </LiquidButton>
                      }
                    </article>
                  ))}
                </div>
              }
            </section>
          ) : null}
          {$.paymentEnabled ? (
            <section data-s-33af2fe1f="">
              {
                <h2 data-s-33af2fe1f="" className="views-user-subscriptions-view__heading">
                  {ui.text($.t('userSubscriptions.availableSubscriptions'))}
                </h2>
              }
              {
                <PaymentView
                  {...ui.props({
                    'data-s-33af2fe1f': '',
                    ref: ctx.attach('paymentViewRef', paymentViewRef),
                    checkoutMode: 'subscription',
                    embedded: true,
                    showActiveSubscriptions: false,
                    onSubscriptionUpdated: $.loadSubscriptions,
                  })}
                />
              }
            </section>
          ) : null}
        </div>
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-33af2fe1f': '',
            show: $.showActivationConfirm,
            title: $.t('userSubscriptions.activateNowTitle'),
            message: $.activationConfirmMessage,
            confirmText: $.t('userSubscriptions.confirmActivateNow'),
            danger: true,
            onConfirm: $.activatePendingNow,
            onCancel: $.closeActivationConfirm,
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-33af2fe1f': '',
            show: $.showResetCardConfirm,
            title: $.t('userSubscriptions.resetCards.confirmTitle'),
            message: $.resetCardConfirmMessage,
            confirmText: $.t('userSubscriptions.resetCards.confirm'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.consumeResetCard,
            onCancel: $.closeResetCardConfirm,
          })}
        />
      }
    </AppLayout>
  )
})
