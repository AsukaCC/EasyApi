import { computed } from '@/ui/state'
import './StatusBadge.css'

import * as ui from '@/ui/view'

export default ui.view('StatusBadge', ['status', 'label'], [], [], (ctx) => {
  const props = ctx.inputs<{
    status: string
    label: string
  }>()

  const variantClass = computed(() => {
    switch (props.status) {
      case 'active':
      case 'success':
        return 'status-fill--success'
      case 'disabled':
      case 'inactive':
      case 'warning':
        return 'status-fill--warning'
      case 'error':
      case 'danger':
        return 'status-fill--danger'
      default:
        return 'status-fill--neutral'
    }
  })

  const $ = ui.bindings({ variantClass })
  return () => (
    <div data-s-04075cbfb="" className="status-badge">
      {
        <span
          {...ui.dom({ 'data-s-04075cbfb': '', className: ['status-badge__indicator', $.variantClass] })}
        />
      }
      {
        <span data-s-04075cbfb="" className="status-badge__label">
          {ui.text(ctx.props.label)}
        </span>
      }
    </div>
  )
})
