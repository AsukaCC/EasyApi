import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from './BaseDialog'

import * as ui from '@/ui/view'

export default ui.view(
  'ExportProgressDialog',
  ['show', 'progress', 'current', 'total', 'estimatedTime'],
  ['onCancel'],
  ['show'],
  (ctx) => {
    interface Props {
      show: boolean
      progress: number
      current: number
      total: number
      estimatedTime: string
    }

    interface Emits {
      (e: 'cancel'): void
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<Emits>()
    const { t } = useI18n()

    const normalizedProgress = computed(() => {
      const value = Number.isFinite(props.progress) ? props.progress : 0
      return Math.min(100, Math.max(0, Math.round(value)))
    })

    const handleCancel = () => {
      emit('cancel')
    }

    const $ = ui.bindings({ t, handleCancel, normalizedProgress })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('usage.exporting'),
          width: 'narrow',
          onClose: $.handleCancel,
          slots: {
            footer: () => (
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  onClick: $.handleCancel,
                  type: 'button',
                  className: 'components-common-export-progress-dialog__action',
                })}
              >
                {ui.text($.t('usage.cancelExport'))}
              </LiquidButton>
            ),
          },
        })}
      >
        {
          <div className="components-common-export-progress-dialog__panel">
            {
              <div className="components-common-export-progress-dialog__panel-2">
                {ui.text($.t('usage.exportingProgress'))}
              </div>
            }
            {
              <div className="components-common-export-progress-dialog__panel-3">
                {
                  <span>
                    {ui.text(
                      $.t('usage.exportedCount', {
                        current: ctx.props.current,
                        total: ctx.props.total,
                      }),
                    )}
                  </span>
                }
                {
                  <span className="components-common-export-progress-dialog__text">
                    {ui.text($.normalizedProgress)}
                    {'%'}
                  </span>
                }
              </div>
            }
            {
              <div className="components-common-export-progress-dialog__panel-4">
                {
                  <div
                    {...ui.dom({
                      role: 'progressbar',
                      'aria-valuenow': $.normalizedProgress,
                      'aria-valuemin': '0',
                      'aria-valuemax': '100',
                      'aria-label': `${$.t('usage.exportingProgress')}: ${$.normalizedProgress}%`,
                      className: 'components-common-export-progress-dialog__panel-5',
                      style: {
                        width: `${$.normalizedProgress}%`,
                      },
                    })}
                  />
                }
              </div>
            }
            {ctx.props.estimatedTime ? (
              <div
                className="components-common-export-progress-dialog__panel-6"
                aria-live="polite"
                aria-atomic="true"
              >
                {ui.text(
                  $.t('usage.estimatedTime', {
                    time: ctx.props.estimatedTime,
                  }),
                )}
              </div>
            ) : null}
          </div>
        }
      </BaseDialog>
    )
  },
)
