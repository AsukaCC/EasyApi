import { computed } from '@/ui/state'
import { formatScaled } from '@/utils/pricing'
import './PricingRow.css'

import * as ui from '@/ui/view'

export default ui.view('PricingRow', ['label', 'value', 'unit', 'scale'], [], [], (ctx) => {
  const props = ctx.defaults<{
    label: string
    value: number | null
    unit: string
    scale: number
  }>({ value: null })

  const display = computed(() =>
    props.value == null ? '-' : `${formatScaled(props.value, props.scale)} ${props.unit}`,
  )

  const $ = ui.bindings({ display })
  return () => (
    <div data-s-3f5adfbe7="" className="pricing-row">
      {
        <span data-s-3f5adfbe7="" className="pricing-row__label">
          {ui.text(ctx.props.label)}
        </span>
      }
      {
        <span data-s-3f5adfbe7="" className="pricing-row__value">
          {ui.text($.display)}
        </span>
      }
    </div>
  )
})
