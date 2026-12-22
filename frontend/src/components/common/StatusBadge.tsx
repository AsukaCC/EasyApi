import { computed } from '@/ui/state'
import { Badge } from '@asukacc/liquid-sc/badge'

import * as ui from '@/ui/view'

export default ui.view('StatusBadge', ['status', 'label'], [], [], (ctx) => {
  const props = ctx.inputs<{
    status: string
    label: string
  }>()

  const badgeVariant = computed<'success' | 'warning' | 'destructive' | 'secondary'>(() => {
    switch (props.status) {
      case 'active':
      case 'success':
        return 'success'
      case 'disabled':
      case 'inactive':
      case 'warning':
        return 'warning'
      case 'error':
      case 'danger':
        return 'destructive'
      default:
        return 'secondary'
    }
  })

  const $ = ui.bindings({ badgeVariant })
  return () => (
    <Badge size="sm" dot variant={$.badgeVariant}>
      {ui.text(ctx.props.label)}
    </Badge>
  )
})
