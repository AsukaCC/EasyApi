import type { ReactNode } from 'react'
import { useLoadingFeedback } from '@/composables/useLoadingFeedback'
import LoadingSpinner from './LoadingSpinner'
import * as ui from '@/ui/view'

type Props = { loading: boolean; loadingText: string }

function ButtonContent({ loading, loadingText, children }: Props & { children: ReactNode }) {
  const visible = useLoadingFeedback(loading)
  return (
    <span className="inline-grid place-items-center whitespace-nowrap" aria-busy={loading || undefined}>
      <span className={'col-start-1 row-start-1 inline-flex items-center gap-2' + (visible ? ' invisible' : '')}
        aria-hidden={visible || undefined}>{children}</span>
      <span className={'col-start-1 row-start-1 inline-flex items-center gap-2' + (visible ? '' : ' invisible')}
        aria-hidden={!visible || undefined}>
        {visible ? <LoadingSpinner size="xs" color="inherit" decorative /> : <span className="size-3.5" />}
        {loadingText}
      </span>
    </span>
  )
}

export default ui.view('LoadingButtonContent', ['loading', 'loadingText'], [], ['loading'], (ctx) => {
  const props = ctx.inputs<Props>()
  return () => (
    <ButtonContent loading={props.loading} loadingText={props.loadingText}>
      {ctx.slot('default', {})}
    </ButtonContent>
  )
})
