import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { SubscriptionPlan } from '@/types/payment'
import type { UserSubscription } from '@/types'
import { useAppStore } from '@/stores/app'
import { hasPeakRate as groupHasPeakRate, formatPeakRateWindow, serverTimezoneLabel } from '@/utils/peak-rate'
import { formatPoints } from '@/utils/format'
import { planValiditySuffix } from './validity'
import {
  subscriptionPlanHasQuota,
  subscriptionPlanLimitPoints,
  subscriptionPlanOriginalPricePoints,
  subscriptionPlanPricePoints,
} from './planPoints'
import {
  platformAccentBarClass,
  platformBadgeLightClass,
  platformBorderClass,
  platformTextClass,
  platformIconClass,
  platformButtonClass,
  platformDiscountClass,
  platformLabel,
} from '@/utils/platformColors'
import './SubscriptionPlanCard.css'

import * as ui from '@/ui/view'

export default ui.view(
  'SubscriptionPlanCard',
  ['plan', 'activeSubscriptions', 'pendingPlatforms'],
  ['onSelect'],
  [],
  (ctx) => {
    const props = ctx.inputs<{
      plan: SubscriptionPlan
      activeSubscriptions?: UserSubscription[]
      pendingPlatforms?: string[]
    }>()
    const emit = ctx.events<{ select: [plan: SubscriptionPlan] }>()
    const { t, locale } = useI18n()
    const localeCode = computed(() => String(locale.value || ''))

    const platform = computed(() => props.plan.group_platform || '')
    const isRenewal = computed(
      () =>
        props.activeSubscriptions?.some((s) => s.group_id === props.plan.group_id && s.status === 'active') ??
        false,
    )

    // Derived color classes from central config
    const accentClass = computed(() => platformAccentBarClass(platform.value))
    const borderClass = computed(() => platformBorderClass(platform.value))
    const badgeLightClass = computed(() => platformBadgeLightClass(platform.value))
    const textClass = computed(() => platformTextClass(platform.value))
    const iconClass = computed(() => platformIconClass(platform.value))
    const btnClass = computed(() => platformButtonClass(platform.value))
    const discountClass = computed(() => platformDiscountClass(platform.value))
    const pLabel = computed(() => platformLabel(platform.value))
    const planPricePoints = computed(() => subscriptionPlanPricePoints(props.plan))
    const planOriginalPricePoints = computed(() => subscriptionPlanOriginalPricePoints(props.plan))
    const dailyLimitPoints = computed(() => subscriptionPlanLimitPoints(props.plan, 'daily'))
    const weeklyLimitPoints = computed(() => subscriptionPlanLimitPoints(props.plan, 'weekly'))
    const monthlyLimitPoints = computed(() => subscriptionPlanLimitPoints(props.plan, 'monthly'))
    const resetCardCount = computed(() => Math.max(0, props.plan.reset_card_count ?? 0))
    const resetCardValidityDays = computed(() => props.plan.reset_card_validity_days ?? 30)
    const planHasQuota = computed(() => subscriptionPlanHasQuota(props.plan))
    const soldOut = computed(
      () => props.plan.stock_enabled === true && (props.plan.stock_available ?? 0) <= 0,
    )
    const pendingBlocked = computed(() => props.pendingPlatforms?.includes(platform.value) ?? false)
    const unavailable = computed(() => soldOut.value || pendingBlocked.value)

    const discountText = computed(() => {
      if (!planOriginalPricePoints.value || planOriginalPricePoints.value <= 0) return ''
      const pct = Math.round((1 - planPricePoints.value / planOriginalPricePoints.value) * 100)
      return pct > 0 ? `-${pct}%` : ''
    })

    const rateDisplay = computed(() => {
      const rate = props.plan.rate_multiplier ?? 1
      return `×${Number(rate.toPrecision(10))}`
    })

    const appStore = useAppStore()

    const hasPeakRate = computed(() => groupHasPeakRate(props.plan))

    const peakRateDisplay = computed(() => {
      return formatPeakRateWindow(
        props.plan,
        serverTimezoneLabel(appStore.cachedPublicSettings?.server_utc_offset),
      )
    })

    const validitySuffix = computed(() => planValiditySuffix(props.plan, t))

    const $ = ui.bindings({
      borderClass,
      accentClass,
      textClass,
      formatPoints,
      planPricePoints,
      localeCode,
      badgeLightClass,
      pLabel,
      validitySuffix,
      planOriginalPricePoints,
      discountClass,
      discountText,
      t,
      soldOut,
      rateDisplay,
      peakRateDisplay,
      hasPeakRate,
      dailyLimitPoints,
      weeklyLimitPoints,
      monthlyLimitPoints,
      resetCardCount,
      resetCardValidityDays,
      planHasQuota,
      iconClass,
      btnClass,
      unavailable,
      emit,
      pendingBlocked,
      isRenewal,
    })
    return () => (
      <div {...ui.dom({ 'data-s-7503092fd': '', className: ['subscription-plan-card', $.borderClass] })}>
        {
          <div
            {...ui.dom({
              'data-s-7503092fd': '',
              className: ['subscription-plan-card__accent', $.accentClass],
            })}
          />
        }
        {
          <div data-s-7503092fd="" className="subscription-plan-card__body">
            {
              <div data-s-7503092fd="" className="subscription-plan-card__header">
                {
                  <div
                    data-s-7503092fd=""
                    className="subscription-plan-card__intro"
                    data-testid="plan-card-intro"
                  >
                    {
                      <h3
                        {...ui.dom({
                          'data-s-7503092fd': '',
                          title: ctx.props.plan.name,
                          className: 'subscription-plan-card__title',
                          'data-testid': 'plan-card-title',
                        })}
                      >
                        {ui.text(ctx.props.plan.name)}
                      </h3>
                    }
                    {ctx.props.plan.description ? (
                      <p data-s-7503092fd="" className="subscription-plan-card__description">
                        {ui.text(ctx.props.plan.description)}
                      </p>
                    ) : null}
                  </div>
                }
                {
                  <div
                    data-s-7503092fd=""
                    className="subscription-plan-card__pricing"
                    data-testid="plan-card-pricing"
                  >
                    {
                      <div
                        data-s-7503092fd=""
                        className="subscription-plan-card__price-row"
                        data-testid="plan-card-price-row"
                      >
                        {
                          <span
                            {...ui.dom({
                              'data-s-7503092fd': '',
                              className: ['subscription-plan-card__price', $.textClass],
                            })}
                          >
                            {ui.text($.formatPoints($.planPricePoints, $.localeCode))}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-7503092fd=""
                        className="subscription-plan-card__period-row"
                        data-testid="plan-card-period-row"
                      >
                        {
                          <span
                            {...ui.dom({
                              'data-s-7503092fd': '',
                              className: ['subscription-plan-card__platform', $.badgeLightClass],
                              'data-testid': 'plan-card-platform',
                            })}
                          >
                            {ui.text($.pLabel)}
                          </span>
                        }
                        {
                          <span data-s-7503092fd="" className="subscription-plan-card__period">
                            {'/ '}
                            {ui.text($.validitySuffix)}
                          </span>
                        }
                      </div>
                    }
                    {$.planOriginalPricePoints != null && $.planOriginalPricePoints > 0 ? (
                      <div data-s-7503092fd="" className="subscription-plan-card__discount-row">
                        {
                          <span data-s-7503092fd="" className="subscription-plan-card__original-price">
                            {ui.text($.formatPoints($.planOriginalPricePoints, $.localeCode))}
                          </span>
                        }
                        {
                          <span
                            {...ui.dom({
                              'data-s-7503092fd': '',
                              className: ['subscription-plan-card__discount', $.discountClass],
                            })}
                          >
                            {ui.text($.discountText)}
                          </span>
                        }
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            }
            {
              <div data-s-7503092fd="" className="subscription-plan-card__quota-grid">
                {ctx.props.plan.stock_enabled ? (
                  <div data-s-7503092fd="" className="subscription-plan-card__quota-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.stock'))}
                      </span>
                    }
                    {
                      <span
                        {...ui.dom({
                          'data-s-7503092fd': '',
                          className: [
                            'subscription-plan-card__stock',
                            $.soldOut
                              ? 'subscription-plan-card__stock--sold-out'
                              : 'subscription-plan-card__stock--available',
                          ],
                        })}
                      >
                        {ui.text(
                          $.soldOut
                            ? $.t('payment.planCard.soldOut')
                            : $.t('payment.planCard.stockRemaining', {
                                count: ctx.props.plan.stock_available ?? 0,
                              }),
                        )}
                      </span>
                    }
                  </div>
                ) : null}
                {
                  <div data-s-7503092fd="" className="subscription-plan-card__quota-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.rate'))}
                      </span>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-value">
                        {ui.text($.rateDisplay)}
                      </span>
                    }
                  </div>
                }
                {$.hasPeakRate ? (
                  <div data-s-7503092fd="" className="subscription-plan-card__peak-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.peakRate'))}
                      </span>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__peak-value">
                        {ui.text($.peakRateDisplay)}
                      </span>
                    }
                  </div>
                ) : null}
                {$.dailyLimitPoints != null ? (
                  <div data-s-7503092fd="" className="subscription-plan-card__quota-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.dailyLimit'))}
                      </span>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-value">
                        {ui.text($.formatPoints($.dailyLimitPoints, $.localeCode))}
                      </span>
                    }
                  </div>
                ) : null}
                {$.weeklyLimitPoints != null ? (
                  <div data-s-7503092fd="" className="subscription-plan-card__quota-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.weeklyLimit'))}
                      </span>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-value">
                        {ui.text($.formatPoints($.weeklyLimitPoints, $.localeCode))}
                      </span>
                    }
                  </div>
                ) : null}
                {$.monthlyLimitPoints != null ? (
                  <div data-s-7503092fd="" className="subscription-plan-card__quota-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.monthlyLimit'))}
                      </span>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-value">
                        {ui.text($.formatPoints($.monthlyLimitPoints, $.localeCode))}
                      </span>
                    }
                  </div>
                ) : null}
                {$.resetCardCount > 0 ? (
                  <div data-s-7503092fd="" className="subscription-plan-card__quota-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.resetCards'))}
                      </span>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-value">
                        {ui.text(
                          $.t('payment.planCard.resetCardsValue', {
                            count: $.resetCardCount,
                            days: $.resetCardValidityDays,
                          }),
                        )}
                      </span>
                    }
                  </div>
                ) : null}
                {!$.planHasQuota ? (
                  <div data-s-7503092fd="" className="subscription-plan-card__quota-row">
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-label">
                        {ui.text($.t('payment.planCard.quota'))}
                      </span>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__quota-value">
                        {ui.text($.t('payment.planCard.unlimited'))}
                      </span>
                    }
                  </div>
                ) : null}
              </div>
            }
            {ctx.props.plan.features.length > 0 ? (
              <div data-s-7503092fd="" className="subscription-plan-card__feature-list">
                {ui.list(ctx.props.plan.features, (feature) => (
                  <div key={feature} data-s-7503092fd="" className="subscription-plan-card__feature">
                    {
                      <svg
                        {...ui.dom({
                          'data-s-7503092fd': '',
                          className: ['subscription-plan-card__feature-icon', $.iconClass],
                          fill: 'none',
                          viewBox: '0 0 24 24',
                          stroke: 'currentColor',
                          strokeWidth: '2.5',
                        })}
                      >
                        {
                          <path
                            data-s-7503092fd=""
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            d="M4.5 12.75l6 6 9-13.5"
                          />
                        }
                      </svg>
                    }
                    {
                      <span data-s-7503092fd="" className="subscription-plan-card__feature-text">
                        {ui.text(feature)}
                      </span>
                    }
                  </div>
                ))}
              </div>
            ) : null}
            {<div data-s-7503092fd="" className="subscription-plan-card__spacer" />}
            {
              <LiquidButton
                {...ui.props({
                  'data-s-7503092fd': '',
                  variant: 'ghost',
                  type: 'button',
                  className: ['subscription-plan-card__subscribe', $.btnClass],
                  disabled: $.unavailable,
                  onClick: () => {
                    !$.unavailable && $.emit('select', ctx.props.plan)
                  },
                })}
              >
                {ui.text(
                  $.soldOut
                    ? $.t('payment.planCard.soldOut')
                    : $.pendingBlocked
                      ? $.t('payment.planCard.pendingExists')
                      : $.isRenewal
                        ? $.t('payment.renewNow')
                        : $.t('payment.subscribeNow'),
                )}
              </LiquidButton>
            }
          </div>
        }
      </div>
    )
  },
)
