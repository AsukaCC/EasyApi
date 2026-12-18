import { LiquidButton } from '@/components/liquid'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { status as fetchChannelMonitorDetail, type UserMonitorDetail } from '@/api/channelMonitor'
import BaseDialog from '@/components/common/BaseDialog'
import { useChannelMonitorFormat } from '@/composables/useChannelMonitorFormat'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorDetailDialog',
  ['show', 'monitorId', 'title'],
  ['onClose'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{
      show: boolean
      monitorId: string | null
      title: string
    }>()

    ctx.events<{
      (e: 'close'): void
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()
    const { statusLabel, statusBadgeClass, formatLatency, formatPercent } = useChannelMonitorFormat()

    const detail = ref<UserMonitorDetail | null>(null)
    const loading = ref(false)
    let requestVersion = 0

    async function load(id: string) {
      const version = ++requestVersion
      detail.value = null
      loading.value = true
      try {
        const result = await fetchChannelMonitorDetail(id)
        if (version === requestVersion) detail.value = result
      } catch (err: unknown) {
        if (version !== requestVersion) return
        appStore.showError(extractApiErrorMessage(err, t('channelStatus.detailLoadError')))
      } finally {
        if (version === requestVersion) loading.value = false
      }
    }

    watch(
      () => [props.show, props.monitorId] as const,
      ([show, id], _, onCleanup) => {
        onCleanup(() => {
          requestVersion++
        })
        if (!show) {
          detail.value = null
          return
        }
        if (id != null) void load(id)
      },
      { immediate: true },
    )

    const $ = ui.bindings({ t, loading, detail, statusBadgeClass, statusLabel, formatLatency, formatPercent })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: ctx.props.title,
          width: 'wide',
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div className="components-user-monitor-detail-dialog__panel-3">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('close')
                      },
                      className: 'btn btn-secondary',
                    })}
                  >
                    {ui.text($.t('channelStatus.closeDetail'))}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {$.loading ? (
          <div className="components-user-monitor-detail-dialog__panel">{ui.text($.t('common.loading'))}</div>
        ) : !$.detail ? (
          <div className="components-user-monitor-detail-dialog__panel">
            {ui.text($.t('channelStatus.detailLoadError'))}
          </div>
        ) : (
          <div className="components-user-monitor-detail-dialog__panel-2">
            {
              <table className="components-user-monitor-detail-dialog__table">
                {
                  <thead className="components-user-monitor-detail-dialog__header">
                    {
                      <tr className="components-user-monitor-detail-dialog__row">
                        {
                          <th className="components-user-monitor-detail-dialog__heading">
                            {ui.text($.t('channelStatus.detailColumns.model'))}
                          </th>
                        }
                        {
                          <th className="components-user-monitor-detail-dialog__heading">
                            {ui.text($.t('channelStatus.detailColumns.latestStatus'))}
                          </th>
                        }
                        {
                          <th className="components-user-monitor-detail-dialog__heading">
                            {ui.text($.t('channelStatus.detailColumns.latestLatency'))}
                          </th>
                        }
                        {
                          <th className="components-user-monitor-detail-dialog__heading">
                            {ui.text($.t('channelStatus.detailColumns.availability7d'))}
                          </th>
                        }
                        {
                          <th className="components-user-monitor-detail-dialog__heading">
                            {ui.text($.t('channelStatus.detailColumns.availability15d'))}
                          </th>
                        }
                        {
                          <th className="components-user-monitor-detail-dialog__heading">
                            {ui.text($.t('channelStatus.detailColumns.availability30d'))}
                          </th>
                        }
                        {
                          <th className="components-user-monitor-detail-dialog__heading">
                            {ui.text($.t('channelStatus.detailColumns.avgLatency7d'))}
                          </th>
                        }
                      </tr>
                    }
                  </thead>
                }
                {
                  <tbody>
                    {ui.list($.detail.models, (m) => (
                      <tr key={m.model} className="components-user-monitor-detail-dialog__row-2">
                        {<td className="components-user-monitor-detail-dialog__cell">{ui.text(m.model)}</td>}
                        {
                          <td className="components-user-monitor-detail-dialog__heading">
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-user-monitor-detail-dialog__text',
                                    $.statusBadgeClass(m.latest_status),
                                  ],
                                })}
                              >
                                {ui.text($.statusLabel(m.latest_status))}
                              </span>
                            }
                          </td>
                        }
                        {
                          <td className="components-user-monitor-detail-dialog__cell-2">
                            {ui.text($.formatLatency(m.latest_latency_ms))}
                          </td>
                        }
                        {
                          <td className="components-user-monitor-detail-dialog__cell-2">
                            {ui.text($.formatPercent(m.availability_7d))}
                          </td>
                        }
                        {
                          <td className="components-user-monitor-detail-dialog__cell-2">
                            {ui.text($.formatPercent(m.availability_15d))}
                          </td>
                        }
                        {
                          <td className="components-user-monitor-detail-dialog__cell-2">
                            {ui.text($.formatPercent(m.availability_30d))}
                          </td>
                        }
                        {
                          <td className="components-user-monitor-detail-dialog__cell-2">
                            {ui.text($.formatLatency(m.avg_latency_7d_ms))}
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
      </BaseDialog>
    )
  },
)
