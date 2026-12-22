import { computed } from '@/ui/state'
import { LiquidButton, LiquidEmpty, buttonVariants } from '@/components/liquid'
import { RouterLink } from '@/router/navigation'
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

    const $ = ui.bindings({ displayTitle })
    return () => (
      <LiquidEmpty>
        <div className="empty-state__icon-surface">
          {ctx.slot('icon', {}, () =>
            ctx.props.icon ? (
              <ui.Dynamic
                {...ui.props({
                  is: ctx.props.icon,
                  className: 'empty-state__icon empty-state-icon',
                  'aria-hidden': 'true',
                })}
              />
            ) : (
              <Icon name="inbox" size="xl" className="empty-state__icon text-muted-foreground" />
            ),
          )}
        </div>
        <h3 className="empty-state-title">{ui.text($.displayTitle)}</h3>
        {ctx.props.description ? (
          <p className="empty-state-description">{ui.text(ctx.props.description)}</p>
        ) : null}
        {ctx.props.actionText || ctx.slots.action ? (
          <div className="empty-state__actions">
            {ctx.slot('action', {}, () =>
              ctx.props.actionText ? (
                ctx.props.actionTo ? (
                  <RouterLink to={ctx.props.actionTo} className={buttonVariants()}>
                    {ctx.props.actionIcon ? <Icon name="plus" size="sm" /> : null}
                    <span>{ui.text(ctx.props.actionText)}</span>
                  </RouterLink>
                ) : (
                  <LiquidButton type="button" onClick={() => ctx.emit('action')}>
                    {ctx.props.actionIcon ? <Icon name="plus" size="sm" /> : null}
                    <span>{ui.text(ctx.props.actionText)}</span>
                  </LiquidButton>
                )
              ) : null,
            )}
          </div>
        ) : null}
      </LiquidEmpty>
    )
  },
)
