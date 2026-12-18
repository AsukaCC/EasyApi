import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { MonitorTimelinePoint } from '@/api/channelMonitor'
import { useChannelMonitorFormat } from '@/composables/useChannelMonitorFormat'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorTimeline',
  ['buckets', 'countdownSeconds', 'length', 'maintenance'],
  [],
  [],
  (ctx) => {
    const props = ctx.defaults<{
      buckets?: MonitorTimelinePoint[]
      countdownSeconds: number
      length?: number
      maintenance?: boolean
    }>({
      buckets: () => [],
      length: 60,
      maintenance: false,
    })

    const { t } = useI18n()
    const { statusLabel, formatLatency, formatRelativeTime } = useChannelMonitorFormat()

    interface Bar {
      colorClass: string
      heightPct: number
      title: string
    }

    // 4 级高度 + 颜色双重编码：高=好+绿，短=坏+红，灰=未测试。
    // 长绿(正常) > 中黄(降级) > 短红(失败/系统错误) > 很短灰(未测试)。
    const STATUS_HEIGHT: Record<string, number> = {
      operational: 100,
      degraded: 65,
      failed: 35,
      error: 35,
      empty: 15,
    }

    const STATUS_COLOR: Record<string, string> = {
      operational: 'status-fill--success',
      degraded: 'status-fill--warning',
      failed: 'status-fill--danger',
      error: 'status-fill--danger',
      empty: 'components-user-monitor-monitor-timeline__state',
    }

    const displayBars = computed<Bar[]>(() => {
      // Real points come newest-first; convert to oldest-first so the rightmost
      // bar represents "now". Pad the left with empty placeholders to keep the
      // bar count stable at `length`.
      const real = [...(props.buckets ?? [])].slice(0, props.length).reverse()

      const padCount = Math.max(0, props.length - real.length)
      const bars: Bar[] = []

      for (let i = 0; i < padCount; i += 1) {
        bars.push({
          colorClass: STATUS_COLOR.empty,
          heightPct: STATUS_HEIGHT.empty,
          title: '',
        })
      }

      for (const point of real) {
        const status = point.status as keyof typeof STATUS_HEIGHT
        const colorClass = STATUS_COLOR[status] ?? STATUS_COLOR.empty
        const heightPct = STATUS_HEIGHT[status] ?? STATUS_HEIGHT.empty
        const latency = formatLatency(point.latency_ms)
        const relative = formatRelativeTime(point.checked_at)
        const label = statusLabel(point.status)
        bars.push({
          colorClass,
          heightPct,
          title: `${relative} · ${label} · ${latency}ms`,
        })
      }

      return bars
    })

    const $ = ui.bindings({ t, displayBars })
    return () => (
      <div className="components-user-monitor-monitor-timeline__panel">
        {
          <div className="components-user-monitor-monitor-timeline__panel-2">
            {
              <span>
                {ui.text(
                  $.t('monitorCommon.history60pts', {
                    n: ctx.props.length,
                  }),
                )}
              </span>
            }
            {
              <span className="components-user-monitor-monitor-timeline__text">
                {ui.text(
                  $.t('monitorCommon.nextUpdateIn', {
                    n: ctx.props.countdownSeconds,
                  }),
                )}
              </span>
            }
          </div>
        }
        {ctx.props.maintenance ? (
          <div className="components-user-monitor-monitor-timeline__panel-3">
            {ui.text($.t('monitorCommon.maintenancePaused'))}
          </div>
        ) : (
          <div className="components-user-monitor-monitor-timeline__panel-4">
            {ui.list($.displayBars, (bar, idx) => (
              <div
                key={idx}
                {...ui.dom({
                  className: ['components-user-monitor-monitor-timeline__panel-5', bar.colorClass],
                  style: {
                    height: bar.heightPct + '%',
                  },
                  title: bar.title,
                })}
              />
            ))}
          </div>
        )}
        {
          <div className="components-user-monitor-monitor-timeline__panel-6">
            {<span>{ui.text($.t('monitorCommon.past'))}</span>}
            {<span>{ui.text($.t('monitorCommon.now'))}</span>}
          </div>
        }
      </div>
    )
  },
)
