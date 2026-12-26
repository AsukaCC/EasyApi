import { useLoadingFeedback } from '@/composables/useLoadingFeedback'
import { useI18n } from '@/i18n'
import * as ui from '@/ui/view'
import './LoadingSpinner.css'

export interface SpinnerProps {
  size?: 'xs' | 'sm' | 'md' | 'lg' | 'xl'
  color?: 'primary' | 'secondary' | 'white' | 'gray' | 'inherit'
}

function Spinner({ size = 'md', color = 'primary', decorative, label }: SpinnerProps & {
  decorative?: boolean
  label: string
}) {
  const visible = useLoadingFeedback(!decorative)
  return (
    <span
      className={'loading-spinner loading-spinner--' + size + ' loading-spinner--' + (color === 'gray' ? 'muted' : color)}
      style={decorative || visible ? undefined : { visibility: 'hidden' }}
      role={visible ? 'status' : undefined}
      aria-label={visible ? label : undefined}
      aria-hidden={!visible || undefined}
    />
  )
}

export default ui.view('LoadingSpinner', ['size', 'color', 'decorative'], [], [], (ctx) => {
  const { t } = useI18n()
  const props = ctx.inputs<SpinnerProps & { decorative?: boolean }>()

  return () => <Spinner size={props.size} color={props.color} decorative={props.decorative} label={t('common.loading')} />
})
