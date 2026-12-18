import { computed } from '@/ui/state'
import type { Component } from '@/ui/state'
import Icon from '@/components/icons/Icon'
import './StatCard.css'

import * as ui from '@/ui/view'

export default ui.view(
  'StatCard',
  ['title', 'value', 'icon', 'iconVariant', 'change', 'changeType', 'formatValue'],
  [],
  [],
  (ctx) => {
    type ChangeType = 'up' | 'down' | 'neutral'
    type IconVariant = 'primary' | 'success' | 'warning' | 'danger'

    interface Props {
      title: string
      value: number | string
      icon?: Component
      iconVariant?: IconVariant
      change?: number
      changeType?: ChangeType
      formatValue?: (value: number | string) => string
    }

    const props = ctx.defaults<Props>({
      changeType: 'neutral',
      iconVariant: 'primary',
    })

    const formattedValue = computed(() => {
      if (props.formatValue) {
        return props.formatValue(props.value)
      }
      if (typeof props.value === 'number') {
        return props.value.toLocaleString()
      }
      return props.value
    })

    const formattedChange = computed(() => {
      if (props.change === undefined) return ''
      const absChange = Math.abs(props.change)
      return `${absChange}%`
    })

    const iconClass = computed(() => {
      const classes: Record<IconVariant, string> = {
        primary: 'stat-icon-primary',
        success: 'stat-icon-success',
        warning: 'stat-icon-warning',
        danger: 'stat-icon-danger',
      }
      return classes[props.iconVariant]
    })

    const trendClass = computed(() => {
      const classes: Record<ChangeType, string> = {
        up: 'stat-trend-up',
        down: 'stat-trend-down',
        neutral: 'stat-card__trend--neutral',
      }
      return classes[props.changeType]
    })

    const $ = ui.bindings({ iconClass, formattedValue, trendClass, formattedChange })
    return () => (
      <div data-s-379709f3a="" className="stat-card">
        {
          <div {...ui.dom({ 'data-s-379709f3a': '', className: ['stat-icon', $.iconClass] })}>
            {ctx.props.icon ? (
              <ui.Dynamic
                {...ui.props({
                  'data-s-379709f3a': '',
                  is: ctx.props.icon,
                  className: 'stat-card__icon',
                  'aria-hidden': 'true',
                })}
              />
            ) : null}
          </div>
        }
        {
          <div data-s-379709f3a="" className="stat-card__content">
            {
              <p data-s-379709f3a="" className="stat-card__title stat-label">
                {ui.text(ctx.props.title)}
              </p>
            }
            {
              <div data-s-379709f3a="" className="stat-card__value-row">
                {
                  <p
                    {...ui.dom({
                      'data-s-379709f3a': '',
                      className: 'stat-value',
                      title: String($.formattedValue),
                    })}
                  >
                    {ui.text($.formattedValue)}
                  </p>
                }
                {ctx.props.change !== undefined ? (
                  <span {...ui.dom({ 'data-s-379709f3a': '', className: ['stat-trend', $.trendClass] })}>
                    {ctx.props.changeType !== 'neutral' ? (
                      <Icon
                        {...ui.props({
                          'data-s-379709f3a': '',
                          name: 'arrowUp',
                          size: 'xs',
                          className: ctx.props.changeType === 'down' && 'stat-card__trend-icon--down',
                        })}
                      />
                    ) : null}{' '}
                    {ui.text($.formattedChange)}
                  </span>
                ) : null}
              </div>
            }
          </div>
        }
      </div>
    )
  },
)
