import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import GroupBadge from './GroupBadge'
import GroupRateDisplay from './GroupRateDisplay'
import type { SubscriptionType, GroupPlatform } from '@/types'
import { useAppStore } from '@/stores/app'
import { formatPeakRateWindow, serverTimezoneLabel } from '@/utils/peak-rate'
import './GroupOptionItem.css'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupOptionItem',
  [
    'name',
    'platform',
    'subscriptionType',
    'rateMultiplier',
    'userRateMultiplier',
    'effectiveRateMultiplier',
    'peakRateEnabled',
    'peakStart',
    'peakEnd',
    'peakRateMultiplier',
    'description',
    'selected',
    'showCheckmark',
  ],
  [],
  [],
  (ctx) => {
    const { t } = useI18n()

    interface Props {
      name: string
      platform: GroupPlatform
      subscriptionType?: SubscriptionType
      rateMultiplier?: number
      userRateMultiplier?: number | null
      effectiveRateMultiplier?: number | null
      peakRateEnabled?: boolean
      peakStart?: string
      peakEnd?: string
      peakRateMultiplier?: number
      description?: string | null
      selected?: boolean
      showCheckmark?: boolean
    }

    const props = ctx.defaults<Props>({
      subscriptionType: 'standard',
      selected: false,
      showCheckmark: true,
      userRateMultiplier: null,
      effectiveRateMultiplier: null,
      peakRateEnabled: false,
    })

    const appStore = useAppStore()

    const hasPeakRate = computed(() => {
      return Boolean(props.peakRateEnabled && props.peakStart && props.peakEnd)
    })

    const peakRateText = computed(() => {
      return formatPeakRateWindow(
        {
          peak_rate_enabled: props.peakRateEnabled,
          peak_start: props.peakStart,
          peak_end: props.peakEnd,
          peak_rate_multiplier: props.peakRateMultiplier,
        },
        serverTimezoneLabel(appStore.cachedPublicSettings?.server_utc_offset),
      )
    })

    const peakRateTitle = computed(() => {
      return t('common.peakRateTooltip', { window: peakRateText.value })
    })

    // Rate pill color matches platform badge color
    const ratePillClass = computed(() => {
      switch (props.platform) {
        case 'anthropic':
          return 'components-common-group-option-item__state'
        case 'openai':
          return 'components-common-group-option-item__state-2'
        default:
          return 'components-common-group-option-item__state-4'
      }
    })

    const $ = ui.bindings({ ratePillClass, peakRateTitle, peakRateText, hasPeakRate })
    return () => (
      <div data-s-189d9000a="" className="components-common-group-option-item__panel">
        {
          <div
            {...ui.dom({
              'data-s-189d9000a': '',
              className: 'components-common-group-option-item__panel-2',
              title: ctx.props.description || undefined,
            })}
          >
            {
              <GroupBadge
                {...ui.props({
                  'data-s-189d9000a': '',
                  name: ctx.props.name,
                  platform: ctx.props.platform,
                  subscriptionType: ctx.props.subscriptionType,
                  showRate: false,
                  className: 'groupOptionItemBadge',
                })}
              />
            }
            {ctx.props.description ? (
              <span data-s-189d9000a="" className="components-common-group-option-item__text">
                {ui.text(ctx.props.description)}
              </span>
            ) : null}
          </div>
        }
        {
          <div data-s-189d9000a="" className="components-common-group-option-item__panel-3">
            {
              <div data-s-189d9000a="" className="components-common-group-option-item__panel-4">
                {ctx.props.rateMultiplier !== undefined ? (
                  <span
                    {...ui.dom({
                      'data-s-189d9000a': '',
                      className: ['components-common-group-option-item__text-5', $.ratePillClass],
                    })}
                  >
                    {
                      <GroupRateDisplay
                        {...ui.props({
                          'data-s-189d9000a': '',
                          rateMultiplier: ctx.props.rateMultiplier,
                          userRateMultiplier: ctx.props.userRateMultiplier,
                          effectiveRateMultiplier: ctx.props.effectiveRateMultiplier,
                          showLabel: true,
                        })}
                      />
                    }
                  </span>
                ) : null}
                {$.hasPeakRate ? (
                  <span
                    {...ui.dom({
                      'data-s-189d9000a': '',
                      className: 'components-common-group-option-item__text-4',
                      title: $.peakRateTitle,
                    })}
                  >
                    {ui.text($.peakRateText)}
                  </span>
                ) : null}
              </div>
            }
            {ctx.props.showCheckmark && ctx.props.selected ? (
              <svg
                {...ui.dom({
                  'data-s-189d9000a': '',
                  className: 'components-common-group-option-item__icon',
                  fill: 'none',
                  stroke: 'currentColor',
                  viewBox: '0 0 24 24',
                  strokeWidth: '2',
                })}
              >
                {<path data-s-189d9000a="" strokeLinecap="round" strokeLinejoin="round" d="M5 13l4 4L19 7" />}
              </svg>
            ) : null}
          </div>
        }
      </div>
    )
  },
)
