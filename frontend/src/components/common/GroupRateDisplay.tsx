import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { formatMultiplier, combinedGroupUserRate } from '@/utils/formatters'
import './GroupRateDisplay.css'

import * as ui from '@/ui/view'

export default ui.view(
  'GroupRateDisplay',
  ['rateMultiplier', 'userRateMultiplier', 'effectiveRateMultiplier', 'showLabel'],
  [],
  [],
  (ctx) => {
    const props = ctx.defaults<{
      rateMultiplier?: number
      userRateMultiplier?: number | null
      effectiveRateMultiplier?: number | null
      showLabel?: boolean
    }>({
      userRateMultiplier: null,
      effectiveRateMultiplier: null,
      showLabel: false,
    })

    const { t } = useI18n()

    const rate = computed(() => {
      const original = combinedGroupUserRate(props.rateMultiplier, null)
      const explicitEffective = combinedGroupUserRate(props.effectiveRateMultiplier, null)
      const effective =
        explicitEffective ?? combinedGroupUserRate(props.rateMultiplier, props.userRateMultiplier)
      const difference = original !== null && effective !== null ? effective - original : 0

      return {
        original,
        effective,
        isActualRate: explicitEffective !== null,
        hasComparison: original !== null && effective !== null && Math.abs(difference) > 1e-9,
        direction: difference < 0 ? 'lower' : difference > 0 ? 'higher' : 'same',
      }
    })

    const comparisonTitle = computed(() => {
      if (!rate.value.hasComparison || rate.value.original === null || rate.value.effective === null)
        return undefined
      return t(rate.value.isActualRate ? 'common.groupRateActualComparison' : 'common.groupRateComparison', {
        original: formatMultiplier(rate.value.original),
        lowest: formatMultiplier(rate.value.effective),
        actual: formatMultiplier(rate.value.effective),
      })
    })

    const $ = ui.bindings({ rate, comparisonTitle, formatMultiplier, t })
    return () =>
      $.rate.effective !== null ? (
        <span
          {...ui.dom({
            'data-s-44adc007e': '',
            className: [
              'group-rate',
              {
                'group-rate--compared': $.rate.hasComparison,
                'group-rate--discount': $.rate.direction === 'lower',
                'group-rate--surcharge': $.rate.direction === 'higher',
              },
            ],
            title: $.comparisonTitle,
          })}
        >
          {$.rate.hasComparison ? (
            <>
              {
                <span data-s-44adc007e="" className="group-rate__original">
                  {ui.text($.formatMultiplier($.rate.original!))}
                  {'x'}
                </span>
              }
              {
                <Icon
                  {...ui.props({
                    'data-s-44adc007e': '',
                    name: 'arrowRight',
                    size: 'xs',
                    className: 'group-rate__arrow',
                  })}
                />
              }
            </>
          ) : null}
          {
            <span data-s-44adc007e="" className="group-rate__effective">
              {ui.text($.formatMultiplier($.rate.effective))}
              {'x'}
            </span>
          }
          {ctx.props.showLabel ? (
            <span data-s-44adc007e="" className="group-rate__label">
              {ui.text($.t('admin.groups.rateLabel'))}
            </span>
          ) : null}
        </span>
      ) : null
  },
)
