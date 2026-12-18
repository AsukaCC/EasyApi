import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import GroupBadge from '@/components/common/GroupBadge'
import PlazaModelPricingTable from './PlazaModelPricingTable'
import type { ModelPlazaGroup } from '@/api/modelPlaza'
import type { GroupPlatform, SubscriptionType } from '@/types'
import { platformBorderStrongClass } from '@/utils/platformColors'
import { hasPeakRate, formatPeakRateWindow, serverTimezoneLabel } from '@/utils/peak-rate'
import { useAppStore } from '@/stores/app'
import './PlazaGroupSection.css'

import * as ui from '@/ui/view'

export default ui.view('PlazaGroupSection', ['group'], [], [], (ctx) => {
  const props = ctx.inputs<{
    group: ModelPlazaGroup
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()

  const peakNote = computed(() => {
    if (!hasPeakRate(props.group)) return ''
    const window = formatPeakRateWindow(
      props.group,
      serverTimezoneLabel(appStore.cachedPublicSettings?.server_utc_offset),
    )
    return t('modelPlaza.detail.peakNote', {
      window,
      multiplier: props.group.peak_rate_multiplier,
    })
  })

  const $ = ui.bindings({ platformBorderStrongClass, t, peakNote })
  return () => (
    <section
      {...ui.dom({
        'data-s-c4ef439d9': '',
        className: [
          'components-model-plaza-plaza-group-section__section',
          [$.platformBorderStrongClass(ctx.props.group.platform)],
        ],
      })}
    >
      {
        <header data-s-c4ef439d9="" className="components-model-plaza-plaza-group-section__header">
          {
            <div data-s-c4ef439d9="" className="components-model-plaza-plaza-group-section__panel">
              {
                <GroupBadge
                  {...ui.props({
                    'data-s-c4ef439d9': '',
                    name: ctx.props.group.name,
                    platform: ctx.props.group.platform as GroupPlatform,
                    subscriptionType: (ctx.props.group.subscription_type || 'standard') as SubscriptionType,
                    rateMultiplier: ctx.props.group.rate_multiplier,
                    userRateMultiplier: ctx.props.group.user_rate_multiplier ?? null,
                    peakRateEnabled: ctx.props.group.peak_rate_enabled,
                    peakStart: ctx.props.group.peak_start,
                    peakEnd: ctx.props.group.peak_end,
                    peakRateMultiplier: ctx.props.group.peak_rate_multiplier,
                    alwaysShowRate: true,
                  })}
                />
              }
              {ctx.props.group.is_exclusive ? (
                <span data-s-c4ef439d9="" className="components-model-plaza-plaza-group-section__text">
                  {
                    <Icon
                      {...ui.props({
                        'data-s-c4ef439d9': '',
                        name: 'shield',
                        size: 'xs',
                        className: 'components-model-plaza-plaza-group-section__icon',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('modelPlaza.badges.exclusive'))}
                </span>
              ) : null}
              {ctx.props.group.subscription_type === 'subscription' ? (
                <span data-s-c4ef439d9="" className="components-model-plaza-plaza-group-section__text-2">
                  {ui.text($.t('modelPlaza.badges.subscription'))}
                </span>
              ) : null}
            </div>
          }
          {ctx.props.group.description ? (
            <p data-s-c4ef439d9="" className="components-model-plaza-plaza-group-section__description">
              {ui.text(ctx.props.group.description)}
            </p>
          ) : null}
          {$.peakNote ? (
            <p data-s-c4ef439d9="" className="components-model-plaza-plaza-group-section__description-2">
              {
                <Icon
                  {...ui.props({
                    'data-s-c4ef439d9': '',
                    name: 'clock',
                    size: 'xs',
                    className: 'components-model-plaza-plaza-group-section__icon',
                  })}
                />
              }{' '}
              {ui.text($.peakNote)}
            </p>
          ) : null}
        </header>
      }
      {
        <div data-s-c4ef439d9="">
          {ctx.props.group.models.length > 0 ? (
            <PlazaModelPricingTable
              {...ui.props({
                'data-s-c4ef439d9': '',
                models: ctx.props.group.models,
                platform: ctx.props.group.platform,
                rateMultiplier: ctx.props.group.rate_multiplier,
                userRateMultiplier: ctx.props.group.user_rate_multiplier ?? null,
                imageRateIndependent: ctx.props.group.image_rate_independent,
                imageRateMultiplier: ctx.props.group.image_rate_multiplier,
              })}
            />
          ) : (
            <p data-s-c4ef439d9="" className="components-model-plaza-plaza-group-section__description-3">
              {ui.text($.t('modelPlaza.detail.noModels'))}
            </p>
          )}
        </div>
      }
    </section>
  )
})
