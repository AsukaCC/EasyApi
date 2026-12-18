import LoadingSpinner from './LoadingSpinner'
import './LoadingButtonContent.css'

import * as ui from '@/ui/view'

export default ui.view('LoadingButtonContent', ['loading', 'loadingText'], [], ['loading'], (ctx) => {
  interface Props {
    loading: boolean
    loadingText: string
  }

  ctx.inputs<Props>()

  return () => (
    <span data-s-ecae39d7f="" className="loading-button-content">
      {
        <span
          {...ui.dom({
            'data-s-ecae39d7f': '',
            className: [
              'loading-button-content__layer loading-button-content__normal',
              {
                'loading-button-content__layer--hidden': ctx.props.loading,
              },
            ],
            'aria-hidden': ctx.props.loading ? 'true' : undefined,
          })}
        >
          {ctx.slot('default', { 'data-s-ecae39d7f': '' })}
        </span>
      }
      {
        <span
          {...ui.dom({
            'data-s-ecae39d7f': '',
            className: [
              'loading-button-content__layer loading-button-content__loading',
              {
                'loading-button-content__layer--hidden': !ctx.props.loading,
              },
            ],
            'aria-hidden': ctx.props.loading ? undefined : 'true',
          })}
        >
          {
            <LoadingSpinner
              {...ui.props({ 'data-s-ecae39d7f': '', size: 'xs', color: 'inherit', decorative: true })}
            />
          }
          {<span data-s-ecae39d7f="">{ui.text(ctx.props.loadingText)}</span>}
        </span>
      }
    </span>
  )
})
