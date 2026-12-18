import { computed, onMounted, onUnmounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { getDynamicRateOffers } from '@/api/userLevel'
import Icon from '@/components/icons/Icon'
import type { DynamicRateOffer } from '@/types'
import { formatDateTimeToMinute } from '@/utils/format'
import './UserDashboardDynamicRateOffer.css'

import * as ui from '@/ui/view'

export default ui.view('UserDashboardDynamicRateOffer', [], [], [], (_ctx) => {
  const { t, locale } = useI18n()
  const offers = ref<DynamicRateOffer[]>([])
  const now = ref(Date.now())
  const activeOffers = computed(() =>
    offers.value.filter(
      (offer) =>
        offer.status !== 'group_unavailable' &&
        offer.status !== 'subscription_required' &&
        Date.parse(offer.start_at) <= now.value &&
        now.value < Date.parse(offer.end_at) &&
        Number.isFinite(offer.discount_coefficient) &&
        offer.discount_coefficient > 0 &&
        offer.discount_coefficient < 1,
    ),
  )

  const activeGroupCount = computed(() => new Set(activeOffers.value.map((offer) => offer.group_id)).size)

  function discountValues(offer: DynamicRateOffer) {
    const number = new Intl.NumberFormat(locale.value, { maximumFractionDigits: 3 })
    return {
      percent: number.format((1 - offer.discount_coefficient) * 100),
      coefficient: String(offer.discount_coefficient),
    }
  }

  function formatAmount(value: number) {
    return new Intl.NumberFormat(locale.value, { maximumFractionDigits: 8 }).format(value)
  }

  function participationRequirement(offer: DynamicRateOffer) {
    switch (offer.status) {
      case 'below_threshold':
        return offer.activation_spend > 0
          ? t('dashboard.dynamicRateOffer.spendProgress', {
              used: formatAmount(offer.usage_7d),
              amount: formatAmount(offer.activation_spend),
            })
          : ''
      case 'quota_exhausted':
        return offer.personal_quota_amount > 0
          ? t('dashboard.dynamicRateOffer.personalQuota', {
              used: formatAmount(offer.personal_used_amount),
              amount: formatAmount(offer.personal_quota_amount),
            })
          : ''
      case 'level_required':
        return t(`dashboard.dynamicRateOffer.requirement.${offer.status}`)
      default:
        return ''
    }
  }

  let clock: ReturnType<typeof setInterval> | undefined
  let refresh: ReturnType<typeof setInterval> | undefined
  let disposed = false
  let fetching = false
  async function loadOffers() {
    if (fetching || disposed) return
    fetching = true
    now.value = Date.now()
    try {
      const result = await getDynamicRateOffers()
      if (!disposed) offers.value = result
    } catch {
      if (!disposed) offers.value = []
    } finally {
      fetching = false
    }
  }
  function refreshOnVisible() {
    if (document.visibilityState === 'visible') void loadOffers()
  }

  onMounted(() => {
    void loadOffers()
    clock = setInterval(() => {
      now.value = Date.now()
    }, 1000)
    refresh = setInterval(() => {
      if (document.visibilityState === 'visible') void loadOffers()
    }, 60_000)
    document.addEventListener('visibilitychange', refreshOnVisible)
  })
  onUnmounted(() => {
    disposed = true
    clearInterval(clock)
    clearInterval(refresh)
    document.removeEventListener('visibilitychange', refreshOnVisible)
  })

  const $ = ui.bindings({
    t,
    activeGroupCount,
    activeOffers,
    discountValues,
    participationRequirement,
    formatDateTimeToMinute,
    locale,
  })
  return () =>
    $.activeOffers.length > 0 ? (
      <section
        {...ui.dom({
          'data-s-c8ca6ef20': '',
          className: 'dashboard-dynamic-rate-offer card',
          'aria-label': $.t('dashboard.dynamicRateOffer.title'),
        })}
      >
        {
          <header data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__header">
            {
              <Icon
                {...ui.props({
                  'data-s-c8ca6ef20': '',
                  name: 'sparkles',
                  size: 'sm',
                  className: 'dashboard-dynamic-rate-offer__icon',
                })}
              />
            }
            {
              <h2 data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__title">
                {ui.text($.t('dashboard.dynamicRateOffer.title'))}
              </h2>
            }
            {
              <span data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__count">
                {ui.text(
                  $.t('dashboard.dynamicRateOffer.groups', {
                    count: $.activeGroupCount,
                  }),
                )}
              </span>
            }
          </header>
        }
        {
          <ul data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__list">
            {ui.list($.activeOffers, (offer) => (
              <li
                key={`${offer.group_id}:${offer.rule_id}`}
                data-s-c8ca6ef20=""
                className="dashboard-dynamic-rate-offer__item"
              >
                {
                  <strong data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__group">
                    {ui.text(offer.group_name || offer.rule_name)}{' '}
                    {
                      <span data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__model">
                        {ui.text(offer.model || $.t('dashboard.dynamicRateOffer.groupDefault'))}
                      </span>
                    }
                  </strong>
                }
                {
                  <span
                    {...ui.dom({
                      'data-s-c8ca6ef20': '',
                      className: 'dashboard-dynamic-rate-offer__discount',
                      title: $.t(
                        offer.apply_user_multiplier
                          ? 'dashboard.dynamicRateOffer.stackedDiscountDetail'
                          : 'dashboard.dynamicRateOffer.discountDetail',
                        $.discountValues(offer),
                      ),
                    })}
                  >
                    {ui.text($.t('dashboard.dynamicRateOffer.discount', $.discountValues(offer)))}
                  </span>
                }
                {
                  <div data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__participation">
                    {
                      <span
                        {...ui.dom({
                          'data-s-c8ca6ef20': '',
                          className: [
                            'dashboard-dynamic-rate-offer__status',
                            {
                              'dashboard-dynamic-rate-offer__status--active':
                                offer.status === 'participating',
                            },
                          ],
                        })}
                      >
                        {ui.text($.t(`dashboard.dynamicRateOffer.status.${offer.status}`))}
                      </span>
                    }
                    {$.participationRequirement(offer) ? (
                      <span data-s-c8ca6ef20="">{ui.text($.participationRequirement(offer))}</span>
                    ) : null}
                  </div>
                }
                {
                  <div data-s-c8ca6ef20="" className="dashboard-dynamic-rate-offer__expiry">
                    {<Icon {...ui.props({ 'data-s-c8ca6ef20': '', name: 'clock', size: 'xs' })} />}
                    {<span data-s-c8ca6ef20="">{ui.text($.t('dashboard.dynamicRateOffer.endsAt'))}</span>}
                    {
                      <time {...ui.dom({ 'data-s-c8ca6ef20': '', datetime: offer.end_at })}>
                        {ui.text($.formatDateTimeToMinute(offer.end_at, $.locale))}
                      </time>
                    }
                  </div>
                }
              </li>
            ))}
          </ul>
        }
      </section>
    ) : null
})
