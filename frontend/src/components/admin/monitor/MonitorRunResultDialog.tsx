import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { CheckResult } from '@/api/admin/channelMonitor'
import BaseDialog from '@/components/common/BaseDialog'
import MonitorQuotaView from '@/components/common/MonitorQuotaView'
import { useChannelMonitorFormat } from '@/composables/useChannelMonitorFormat'

import * as ui from '@/ui/view'

export default ui.view('MonitorRunResultDialog', ['show', 'results'], ['onClose'], ['show'], (ctx) => {
  ctx.inputs<{
    show: boolean
    results: CheckResult[]
  }>()

  ctx.events<{
    (e: 'close'): void
  }>()

  const { t } = useI18n()
  const { statusLabel, statusBadgeClass, formatLatency } = useChannelMonitorFormat()

  const $ = ui.bindings({ t, statusBadgeClass, statusLabel, formatLatency })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.channelMonitor.runResultTitle'),
        width: 'normal',
        onClose: () => {
          ctx.emit('close')
        },
        slots: {
          footer: () => (
            <div className="components-admin-monitor-monitor-run-result-dialog__panel-5">
              {
                <LiquidButton
                  {...ui.props({
                    onClick: () => {
                      ctx.emit('close')
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              }
            </div>
          ),
        },
      })}
    >
      {
        <div className="components-admin-monitor-monitor-run-result-dialog__panel">
          {ui.list(ctx.props.results, (r) => (
            <div key={r.model} className="components-admin-monitor-monitor-run-result-dialog__panel-2">
              {
                <div className="components-admin-monitor-monitor-run-result-dialog__panel-3">
                  {
                    <span className="components-admin-monitor-monitor-run-result-dialog__text">
                      {ui.text(r.model)}
                    </span>
                  }
                  {r.message ? (
                    <span className="components-admin-monitor-monitor-run-result-dialog__text-2">
                      {ui.text(r.message)}
                    </span>
                  ) : null}
                  {
                    <MonitorQuotaView
                      {...ui.props({
                        snapshot: r.quota,
                        className: 'components-admin-monitor-monitor-run-result-dialog__monitor-quota-view',
                      })}
                    />
                  }
                </div>
              }
              {
                <div className="components-admin-monitor-monitor-run-result-dialog__panel-4">
                  {
                    <span
                      {...ui.dom({
                        className: [
                          'components-admin-monitor-monitor-run-result-dialog__text-3',
                          $.statusBadgeClass(r.status),
                        ],
                      })}
                    >
                      {ui.text($.statusLabel(r.status))}
                    </span>
                  }
                  {
                    <span className="components-admin-monitor-monitor-run-result-dialog__text-2">
                      {ui.text($.formatLatency(r.latency_ms))}
                      {' ms'}
                    </span>
                  }
                </div>
              }
            </div>
          ))}
        </div>
      }
    </BaseDialog>
  )
})
