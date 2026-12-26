import { useLoadingFeedback } from '@/composables/useLoadingFeedback'
import { usePageLoading } from '@/composables/usePageLoading'
import { useI18n } from '@/i18n'
import * as ui from '@/ui/view'
import LoadingSpinner, { type SpinnerProps } from './LoadingSpinner'
import './LoadingState.css'

interface LoadingProps extends SpinnerProps {
  variant?: 'page' | 'section' | 'inline'
  label?: string
}

const sizes = { page: 'lg', section: 'md', inline: 'xs' } as const

function Indicator({ variant = 'section', size, color = 'primary', label }: LoadingProps) {
  const visible = useLoadingFeedback(true)
  const Container = variant === 'inline' ? 'span' : 'div'
  if (variant === 'inline' && !visible) return null
  return (
    <Container className={'loading-state loading-state--' + variant} role={visible ? 'status' : undefined}
      aria-live="polite" aria-atomic="true" style={{ visibility: visible ? 'visible' : 'hidden' }}>
      {visible && (
        <>
          <LoadingSpinner size={size ?? sizes[variant]} color={color} decorative />
          <span className="loading-state__label">{label}</span>
        </>
      )}
    </Container>
  )
}

export default ui.view('LoadingState', ['variant', 'label', 'size', 'color'], [], [], (ctx) => {
  const props = ctx.inputs<LoadingProps>()
  const { t } = useI18n()
  usePageLoading(() => props.variant !== 'inline')

  return () => (
    <Indicator variant={props.variant} size={props.size} color={props.color} label={props.label || t('common.loading')} />
  )
})
