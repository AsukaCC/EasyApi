import './CapacityBadge.css'

import * as ui from '@/ui/view'

export default ui.view(
  'CapacityBadge',
  ['colorClass', 'tooltip', 'current', 'max', 'suffix'],
  [],
  [],
  (ctx) => {
    ctx.inputs<{
      colorClass: string
      tooltip?: string
      current: string | number
      max: string | number
      suffix?: string
    }>()

    return () => (
      <span
        {...ui.dom({
          'data-s-f093d624d': '',
          className: ['capacity-badge', ctx.props.colorClass],
          title: ctx.props.tooltip,
        })}
      >
        {ctx.slot('default', { 'data-s-f093d624d': '' })}
        {
          <span data-s-f093d624d="" className="capacity-badge__value">
            {ui.text(ctx.props.current)}
          </span>
        }
        {
          <span data-s-f093d624d="" className="capacity-badge__separator">
            {'/'}
          </span>
        }
        {
          <span data-s-f093d624d="" className="capacity-badge__value">
            {ui.text(ctx.props.max)}
          </span>
        }
        {ctx.props.suffix ? (
          <span data-s-f093d624d="" className="capacity-badge__suffix">
            {ui.text(ctx.props.suffix)}
          </span>
        ) : null}
      </span>
    )
  },
)
