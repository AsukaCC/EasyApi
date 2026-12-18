import { computed } from '@/ui/state'
import './Skeleton.css'

import * as ui from '@/ui/view'

export default ui.view('Skeleton', ['variant', 'width', 'height', 'class'], [], [], (ctx) => {
  interface Props {
    variant?: 'rect' | 'circle' | 'text'
    width?: string | number
    height?: string | number
    class?: string
  }

  const props = ctx.defaults<Props>({
    variant: 'rect',
    width: '100%',
  })

  const customClass = computed(() => props.class || '')

  const style = computed(() => {
    const s: Record<string, string> = {}

    if (props.width) {
      s.width = typeof props.width === 'number' ? `${props.width}px` : props.width
    }

    if (props.height) {
      s.height = typeof props.height === 'number' ? `${props.height}px` : props.height
    } else if (props.variant === 'text') {
      s.height = '1em'
      s.marginTop = '0.25em'
      s.marginBottom = '0.25em'
    }

    return s
  })

  const $ = ui.bindings({ customClass, style })
  return () => (
    <div
      {...ui.dom({
        'data-s-fd147ccf2': '',
        className: [
          'app-skeleton',
          ctx.props.variant === 'circle' ? 'app-skeleton--circle' : 'app-skeleton--rounded',
          $.customClass,
        ],
        style: $.style,
        'aria-hidden': 'true',
      })}
    />
  )
})
