import { computed } from '@/ui/state'
import { LiquidEmpty } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { Component } from '@/ui/state'
import Icon from '@/components/icons/Icon'
import './EmptyState.css'

import * as ui from '@/ui/view'

export default ui.view(
  'EmptyState',
  ['icon', 'title', 'description', 'actionText', 'actionTo', 'actionIcon', 'message'],
  ['onAction'],
  [],
  (ctx) => {
    const { t } = useI18n()

    interface Props {
      icon?: Component | string
      title?: string
      description?: string
      actionText?: string
      actionTo?: string | object
      actionIcon?: boolean
      message?: string
    }

    const props = ctx.defaults<Props>({
      description: '',
      actionIcon: true,
    })

    const displayTitle = computed(() => props.title || t('common.noData'))

    ctx.emit

    const $ = ui.bindings({ displayTitle })
    return () => (
      <LiquidEmpty {...ui.props({ 'data-s-d7b94c6fd': '' })}>
        {
          <div data-s-d7b94c6fd="" className="empty-state__icon-surface">
            {ctx.slot('icon', { 'data-s-d7b94c6fd': '' }, () =>
              ctx.props.icon ? (
                <ui.Dynamic
                  {...ui.props({
                    'data-s-d7b94c6fd': '',
                    is: ctx.props.icon,
                    className: 'empty-state__icon empty-state-icon',
                    'aria-hidden': 'true',
                  })}
                />
              ) : (
                <svg
                  {...ui.dom({
                    'data-s-d7b94c6fd': '',
                    className: 'empty-state__icon empty-state-icon',
                    fill: 'none',
                    stroke: 'currentColor',
                    viewBox: '0 0 24 24',
                    strokeWidth: '1.5',
                  })}
                >
                  {
                    <path
                      data-s-d7b94c6fd=""
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      d="M20 13V6a2 2 0 00-2-2H6a2 2 0 00-2 2v7m16 0v5a2 2 0 01-2 2H6a2 2 0 01-2-2v-5m16 0h-2.586a1 1 0 00-.707.293l-2.414 2.414a1 1 0 01-.707.293h-3.172a1 1 0 01-.707-.293l-2.414-2.414A1 1 0 006.586 13H4"
                    />
                  }
                </svg>
              ),
            )}
          </div>
        }
        {
          <h3 data-s-d7b94c6fd="" className="empty-state-title">
            {ui.text($.displayTitle)}
          </h3>
        }
        {ctx.props.description ? (
          <p data-s-d7b94c6fd="" className="empty-state-description">
            {ui.text(ctx.props.description)}
          </p>
        ) : null}
        {ctx.props.actionText || ctx.slots.action ? (
          <div data-s-d7b94c6fd="" className="empty-state__actions">
            {ctx.slot('action', { 'data-s-d7b94c6fd': '' }, () =>
              ctx.props.actionText ? (
                <ui.Dynamic
                  {...ui.props({
                    'data-s-d7b94c6fd': '',
                    is: ctx.props.actionTo ? 'RouterLink' : 'button',
                    to: ctx.props.actionTo,
                    onClick: () => {
                      !ctx.props.actionTo && ctx.emit('action')
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {ctx.props.actionIcon ? (
                    <Icon
                      {...ui.props({
                        'data-s-d7b94c6fd': '',
                        name: 'plus',
                        size: 'md',
                        className: 'empty-state__action-icon',
                      })}
                    />
                  ) : null}{' '}
                  {ui.text(ctx.props.actionText)}
                </ui.Dynamic>
              ) : null,
            )}
          </div>
        ) : null}
      </LiquidEmpty>
    )
  },
)
