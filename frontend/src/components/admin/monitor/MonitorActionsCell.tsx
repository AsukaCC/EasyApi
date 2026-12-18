import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { ChannelMonitor } from '@/api/admin/channelMonitor'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorActionsCell',
  ['row', 'running', 'duplicating'],
  ['onRun', 'onDuplicate', 'onEdit', 'onDelete'],
  ['running', 'duplicating'],
  (ctx) => {
    const props = ctx.inputs<{
      row: ChannelMonitor
      running: boolean
      duplicating: boolean
    }>()

    ctx.events<{
      (e: 'run', row: ChannelMonitor): void
      (e: 'duplicate', row: ChannelMonitor): void
      (e: 'edit', row: ChannelMonitor): void
      (e: 'delete', row: ChannelMonitor): void
    }>()

    const { t } = useI18n()
    const duplicateTitle = computed(() => {
      if (props.row.api_key_decrypt_failed) return t('admin.channelMonitor.duplicateKeyUnavailable')
      if (props.duplicating) return t('admin.channelMonitor.duplicating')
      return t('admin.channelMonitor.duplicate')
    })

    const $ = ui.bindings({ t, duplicateTitle })
    return () => (
      <div className="components-admin-monitor-monitor-actions-cell__panel">
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              onClick: () => {
                ctx.emit('run', ctx.props.row)
              },
              disabled: ctx.props.running,
              className: 'components-admin-monitor-monitor-actions-cell__action',
            })}
          >
            {
              <Icon
                {...ui.props({
                  name: 'refresh',
                  size: 'sm',
                  className: ctx.props.running ? 'components-admin-monitor-monitor-actions-cell__icon' : '',
                })}
              />
            }
            {
              <span className="components-admin-monitor-monitor-actions-cell__text">
                {ui.text($.t('admin.channelMonitor.runNow'))}
              </span>
            }
          </LiquidButton>
        }
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              'data-testid': 'monitor-duplicate',
              title: $.duplicateTitle,
              disabled: ctx.props.duplicating || Boolean(ctx.props.row.api_key_decrypt_failed),
              onClick: () => {
                ctx.emit('duplicate', ctx.props.row)
              },
              className: 'components-admin-monitor-monitor-actions-cell__action-2',
            })}
          >
            {<Icon {...ui.props({ name: 'copy', size: 'sm' })} />}
            {
              <span className="components-admin-monitor-monitor-actions-cell__text">
                {ui.text(
                  ctx.props.duplicating
                    ? $.t('admin.channelMonitor.duplicating')
                    : $.t('admin.channelMonitor.duplicate'),
                )}
              </span>
            }
          </LiquidButton>
        }
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              onClick: () => {
                ctx.emit('edit', ctx.props.row)
              },
              className: 'components-admin-monitor-monitor-actions-cell__action',
            })}
          >
            {<Icon {...ui.props({ name: 'edit', size: 'sm' })} />}
            {
              <span className="components-admin-monitor-monitor-actions-cell__text">
                {ui.text($.t('common.edit'))}
              </span>
            }
          </LiquidButton>
        }
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              onClick: () => {
                ctx.emit('delete', ctx.props.row)
              },
              className: 'components-admin-monitor-monitor-actions-cell__action-3',
            })}
          >
            {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
            {
              <span className="components-admin-monitor-monitor-actions-cell__text">
                {ui.text($.t('common.delete'))}
              </span>
            }
          </LiquidButton>
        }
      </div>
    )
  },
)
