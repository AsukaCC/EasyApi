import { LiquidButton } from '@/components/liquid'
import {
  QUOTA_THRESHOLD_TYPE_FIXED,
  QUOTA_THRESHOLD_TYPE_PERCENTAGE,
  type QuotaThresholdType,
} from '@/constants/account'
import Select from '@/components/common/Select'

import * as ui from '@/ui/view'

export default ui.view(
  'QuotaNotifyToggle',
  ['enabled', 'threshold', 'thresholdType'],
  ['onUpdateEnabled', 'onUpdateThreshold', 'onUpdateThresholdType'],
  [],
  (ctx) => {
    ctx.inputs<{
      enabled: boolean | null
      threshold: number | null
      thresholdType: QuotaThresholdType | null
    }>()

    const emit = ctx.events<{
      'update:enabled': [value: boolean | null]
      'update:threshold': [value: number | null]
      'update:thresholdType': [value: QuotaThresholdType | null]
    }>()

    const $ = ui.bindings({ emit, QUOTA_THRESHOLD_TYPE_PERCENTAGE, QUOTA_THRESHOLD_TYPE_FIXED })
    return () => (
      <div className="components-account-quota-notify-toggle__panel">
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              type: 'button',
              onClick: () => {
                $.emit('update:enabled', !ctx.props.enabled)
              },
              className: [
                'components-account-quota-notify-toggle__action',
                ctx.props.enabled
                  ? 'components-account-quota-notify-toggle__action-2'
                  : 'components-account-quota-notify-toggle__action-3',
              ],
            })}
          >
            {
              <span
                {...ui.dom({
                  className: [
                    'components-account-quota-notify-toggle__text',
                    ctx.props.enabled ? 'toggle-thumb--on' : 'components-account-quota-notify-toggle__text-2',
                  ],
                })}
              />
            }
          </LiquidButton>
        }
        {ctx.props.enabled ? (
          <>
            {
              <input
                {...ui.dom({
                  value: ctx.props.threshold,
                  onInput: ($event: any) => {
                    $.emit('update:threshold', parseFloat(($event.target as HTMLInputElement).value) || null)
                  },
                  type: 'number',
                  min: '0',
                  max: ctx.props.thresholdType === $.QUOTA_THRESHOLD_TYPE_PERCENTAGE ? 100 : undefined,
                  step: ctx.props.thresholdType === $.QUOTA_THRESHOLD_TYPE_PERCENTAGE ? 1 : 0.01,
                  className: 'components-account-quota-notify-toggle__field input',
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  modelValue: ctx.props.thresholdType || $.QUOTA_THRESHOLD_TYPE_FIXED,
                  options: [
                    {
                      value: $.QUOTA_THRESHOLD_TYPE_FIXED,
                      label: '$',
                    },
                    {
                      value: $.QUOTA_THRESHOLD_TYPE_PERCENTAGE,
                      label: '%',
                    },
                  ],
                  onChange: ($event: any) => {
                    $.emit('update:thresholdType', $event as QuotaThresholdType)
                  },
                  className: 'components-account-quota-notify-toggle__field-2 input',
                })}
              />
            }
          </>
        ) : null}
      </div>
    )
  },
)
