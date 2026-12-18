import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import './LoadingSpinner.css'

import * as ui from '@/ui/view'

export default ui.view('LoadingSpinner', ['size', 'color', 'decorative'], [], [], (ctx) => {
  const { t } = useI18n()

  type SpinnerSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl'
  type SpinnerColor = 'primary' | 'secondary' | 'white' | 'gray' | 'inherit'

  interface Props {
    size?: SpinnerSize
    color?: SpinnerColor
    decorative?: boolean
  }

  const props = ctx.defaults<Props>({
    size: 'md',
    color: 'primary',
    decorative: false,
  })

  const sizeClasses = computed(() => {
    const sizes: Record<SpinnerSize, string> = {
      xs: 'loading-spinner--xs',
      sm: 'loading-spinner--sm',
      md: 'loading-spinner--md',
      lg: 'loading-spinner--lg',
      xl: 'loading-spinner--xl',
    }
    return sizes[props.size]
  })

  const colorClass = computed(() => {
    const colors: Record<SpinnerColor, string> = {
      primary: 'loading-spinner--primary',
      secondary: 'loading-spinner--secondary',
      white: 'loading-spinner--white',
      gray: 'loading-spinner--muted',
      inherit: 'loading-spinner--inherit',
    }
    return colors[props.color]
  })

  const $ = ui.bindings({ sizeClasses, colorClass, t })
  return () => (
    <div
      {...ui.dom({
        'data-s-c5642cee0': '',
        className: ['loading-spinner', $.sizeClasses, $.colorClass],
        role: ctx.props.decorative ? undefined : 'status',
        'aria-label': ctx.props.decorative ? undefined : $.t('common.loading'),
        'aria-hidden': ctx.props.decorative ? 'true' : undefined,
      })}
    >
      {!ctx.props.decorative ? (
        <span data-s-c5642cee0="" className="loading-spinner__label">
          {ui.text($.t('common.loading'))}
        </span>
      ) : null}
    </div>
  )
})
