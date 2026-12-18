import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { hslForPct } from '@/composables/useChannelMonitorFormat'
import './MonitorAvailabilityRow.css'

import * as ui from '@/ui/view'

export default ui.view('MonitorAvailabilityRow', ['windowLabel', 'value', 'samplesLabel'], [], [], (ctx) => {
  const props = ctx.inputs<{
    windowLabel: string
    value: number | null
    samplesLabel?: string
  }>()

  const { t } = useI18n()

  const displayValue = computed(() => {
    if (props.value === null || Number.isNaN(props.value)) return t('monitorCommon.latencyEmpty')
    return props.value.toFixed(2)
  })

  const colorStyle = computed(() => {
    const colour = hslForPct(props.value)
    return colour ? { color: colour } : { color: 'var(--color-text-tertiary)' }
  })

  const $ = ui.bindings({ colorStyle, displayValue })
  return () => (
    <>
      {
        <div data-s-42d5c916d="" className="monitor-availability">
          {
            <div data-s-42d5c916d="" className="monitor-availability__window">
              {ui.text(ctx.props.windowLabel)}
            </div>
          }
          {
            <div data-s-42d5c916d="" className="monitor-availability__value-group">
              {
                <span
                  {...ui.dom({
                    'data-s-42d5c916d': '',
                    className: 'monitor-availability__value',
                    style: $.colorStyle,
                  })}
                >
                  {ui.text($.displayValue)}
                </span>
              }
              {
                <span
                  {...ui.dom({
                    'data-s-42d5c916d': '',
                    className: 'monitor-availability__unit',
                    style: $.colorStyle,
                  })}
                >
                  {'%'}
                </span>
              }
            </div>
          }
        </div>
      }
      {ctx.props.samplesLabel ? (
        <div data-s-42d5c916d="" className="monitor-availability__samples">
          {ui.text(ctx.props.samplesLabel)}
        </div>
      ) : null}
    </>
  )
})
