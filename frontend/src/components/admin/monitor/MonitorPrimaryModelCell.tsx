import { useI18n } from '@/i18n'
import type { ChannelMonitor } from '@/api/admin/channelMonitor'
import HelpTooltip from '@/components/common/HelpTooltip'
import MonitorQuotaView from '@/components/common/MonitorQuotaView'
import { useChannelMonitorFormat } from '@/composables/useChannelMonitorFormat'

import * as ui from '@/ui/view'

export default ui.view('MonitorPrimaryModelCell', ['row'], [], [], (ctx) => {
  ctx.inputs<{
    row: ChannelMonitor
  }>()

  const { t } = useI18n()
  const { statusLabel, statusBadgeClass, formatLatency } = useChannelMonitorFormat()

  const $ = ui.bindings({ statusBadgeClass, statusLabel, t, formatLatency })
  return () => (
    <div className="components-admin-monitor-monitor-primary-model-cell__panel">
      {
        <div className="components-admin-monitor-monitor-primary-model-cell__panel-2">
          {
            <span className="components-admin-monitor-monitor-primary-model-cell__text">
              {ui.text(ctx.props.row.primary_model)}
            </span>
          }
          {
            <HelpTooltip
              {...ui.props({
                slots: {
                  trigger: () => (
                    <span
                      {...ui.dom({
                        className: [
                          'components-admin-monitor-monitor-primary-model-cell__text-2',
                          $.statusBadgeClass(ctx.props.row.primary_status),
                        ],
                      })}
                    >
                      {ui.text($.statusLabel(ctx.props.row.primary_status))}
                    </span>
                  ),
                },
              })}
            >
              {
                <div className="components-admin-monitor-monitor-primary-model-cell__panel-3">
                  {
                    <div className="components-admin-monitor-monitor-primary-model-cell__panel-4">
                      {ui.text(ctx.props.row.primary_model)}{' '}
                      {
                        <span
                          {...ui.dom({
                            className: [
                              'components-admin-monitor-monitor-primary-model-cell__text-3',
                              $.statusBadgeClass(ctx.props.row.primary_status),
                            ],
                          })}
                        >
                          {ui.text($.statusLabel(ctx.props.row.primary_status))}
                        </span>
                      }
                    </div>
                  }
                  {(ctx.props.row.extra_models?.length ?? 0) === 0 ? (
                    <div className="components-admin-monitor-monitor-primary-model-cell__panel-5">
                      {ui.text($.t('monitorCommon.extraModelsEmpty'))}
                    </div>
                  ) : (
                    <div className="components-admin-monitor-monitor-primary-model-cell__panel-6">
                      {
                        <div className="components-admin-monitor-monitor-primary-model-cell__panel-7">
                          {ui.text($.t('monitorCommon.extraModelsHeader'))}
                        </div>
                      }
                      {
                        <table className="components-admin-monitor-monitor-primary-model-cell__table">
                          {
                            <thead>
                              {
                                <tr className="components-admin-monitor-monitor-primary-model-cell__row">
                                  {
                                    <th className="components-admin-monitor-monitor-primary-model-cell__heading">
                                      {ui.text($.t('admin.channelMonitor.columns.primaryModel'))}
                                    </th>
                                  }
                                  {
                                    <th className="components-admin-monitor-monitor-primary-model-cell__heading">
                                      {ui.text($.t('admin.channelMonitor.columns.actions'))}
                                    </th>
                                  }
                                  {
                                    <th className="components-admin-monitor-monitor-primary-model-cell__heading-2">
                                      {ui.text($.t('admin.channelMonitor.columns.latency'))}
                                    </th>
                                  }
                                </tr>
                              }
                            </thead>
                          }
                          {
                            <tbody>
                              {ui.list(ctx.props.row.extra_models_status || [], (m) => (
                                <tr key={m.model}>
                                  {
                                    <td className="components-admin-monitor-monitor-primary-model-cell__cell">
                                      {ui.text(m.model)}
                                    </td>
                                  }
                                  {
                                    <td className="components-admin-monitor-monitor-primary-model-cell__cell-2">
                                      {
                                        <span
                                          {...ui.dom({
                                            className: [
                                              'components-admin-monitor-monitor-primary-model-cell__text-4',
                                              $.statusBadgeClass(m.status),
                                            ],
                                          })}
                                        >
                                          {ui.text($.statusLabel(m.status))}
                                        </span>
                                      }
                                    </td>
                                  }
                                  {
                                    <td className="components-admin-monitor-monitor-primary-model-cell__cell-3">
                                      {ui.text($.formatLatency(m.latency_ms))}
                                    </td>
                                  }
                                </tr>
                              ))}
                            </tbody>
                          }
                        </table>
                      }
                    </div>
                  )}
                </div>
              }
            </HelpTooltip>
          }
        </div>
      }
      {<MonitorQuotaView {...ui.props({ snapshot: ctx.props.row.latest_quota })} />}
    </div>
  )
})
