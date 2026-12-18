import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import LoadingSpinner from './LoadingSpinner'
import Skeleton from './Skeleton'
import { usePageLoading } from '@/composables/usePageLoading'
import './LoadingState.css'

import * as ui from '@/ui/view'

export default ui.view('LoadingState', ['variant', 'label', 'size', 'color'], [], [], (ctx) => {
  type LoadingStateVariant = 'page' | 'section' | 'inline'
  type LoadingStateColor = 'primary' | 'secondary' | 'white' | 'gray' | 'inherit'
  type SpinnerSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl'

  interface Props {
    variant?: LoadingStateVariant
    label?: string
    size?: SpinnerSize
    color?: LoadingStateColor
  }

  const props = ctx.defaults<Props>({
    variant: 'section',
    label: '',
    size: undefined,
    color: 'primary',
  })

  const { t } = useI18n()
  usePageLoading(() => props.variant !== 'inline')

  const resolvedLabel = computed(() => props.label || t('common.loading'))
  const resolvedSize = computed<SpinnerSize>(() => {
    if (props.size) return props.size
    if (props.variant === 'page') return 'lg'
    if (props.variant === 'inline') return 'xs'
    return 'md'
  })

  const $ = ui.bindings({ resolvedSize, resolvedLabel })
  return () => (
    <div
      {...ui.dom({
        'data-s-6c6e1b908': '',
        className: ['loading-state', `loading-state--${ctx.props.variant}`],
        role: 'status',
        'aria-live': 'polite',
        'aria-busy': 'true',
      })}
    >
      {ctx.props.variant === 'inline' ? (
        <>
          {
            <LoadingSpinner
              {...ui.props({
                'data-s-6c6e1b908': '',
                size: $.resolvedSize,
                color: ctx.props.color,
                decorative: true,
              })}
            />
          }
          {
            <span data-s-6c6e1b908="" className="loading-state__label">
              {ui.text($.resolvedLabel)}
            </span>
          }
        </>
      ) : (
        <>
          {
            <span data-s-6c6e1b908="" className="sr-only">
              {ui.text($.resolvedLabel)}
            </span>
          }
          {
            <div data-s-6c6e1b908="" className="loading-state__skeleton" aria-hidden="true">
              {<Skeleton {...ui.props({ 'data-s-6c6e1b908': '', width: '34%', height: '1.25rem' })} />}
              {ctx.props.variant === 'page' ? (
                <div data-s-6c6e1b908="" className="loading-state__summary">
                  {ui.list(3, (index) => (
                    <Skeleton key={index} {...ui.props({ 'data-s-6c6e1b908': '', height: '5rem' })} />
                  ))}
                </div>
              ) : null}
              {ui.list(4, (index) => (
                <Skeleton
                  key={index}
                  {...ui.props({
                    'data-s-6c6e1b908': '',
                    width: index === 4 ? '68%' : '100%',
                    height: '1rem',
                  })}
                />
              ))}
            </div>
          }
        </>
      )}
    </div>
  )
})
