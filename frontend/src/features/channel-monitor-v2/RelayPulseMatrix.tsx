import { LiquidButton, LiquidBadge } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { useI18n } from '@/i18n'
import { computed, reactive, ref, watch } from '@/ui/state'
import type {
  LatencyMetric,
  MonitorCoverage,
  MonitorHealth,
  MonitorMatrixBucket,
  MonitorMatrixRow,
  MonitorMetric,
} from '@/api/channelMonitorV2'
import EmptyState from '@/components/common/EmptyState'
import Icon from '@/components/icons/Icon'
import {
  formatLatencyPrivacy,
  formatMonitorMs,
  formatMonitorPercent,
  formatMonitorSuccessRateFromError,
  formatMonitorThroughput,
  formatMonitorTokensPerSecond,
  tokensPerSecondFromTpm,
  errorRateClass,
  healthModeScore,
} from '@/features/channel-monitor-v2/monitorFormat'
import {
  applyWheelZoom,
  clientXRatio,
  isZoomed,
  resetZoom,
  sliceByZoom,
  type ZoomState,
} from '@/features/channel-monitor-v2/monitorZoom'
import './RelayPulseMatrix.css'

import * as ui from '@/ui/view'

export default ui.view(
  'RelayPulseMatrix',
  ['rows', 'coverage', 'healthMode', 'showThroughput'],
  [],
  [],
  (ctx) => {
    type HealthMode = 'overall' | 'success' | 'ttft' | 'cache'
    const { t, locale } = useI18n()

    const props = ctx.defaults<{
      rows: MonitorMatrixRow[]
      coverage: MonitorCoverage
      healthMode: HealthMode
      /** When false, RPM/TPM are omitted from tooltips (user scale privacy). */
      showThroughput?: boolean
    }>({ showThroughput: true })

    type AlignedSlot = { start: string; bucket?: MonitorMatrixBucket }

    const floatingTooltip = reactive({
      visible: false,
      x: 0,
      y: 0,
      lines: [] as string[],
    })

    const scrollRef = ref<HTMLElement | null>(null)
    const zoom = ref<ZoomState>(resetZoom())
    const zoomed = computed(() => isZoomed(zoom.value))

    const allBucketStarts = computed(() => {
      // X-axis always spans the UI-selected range [requested_start, requested_end).
      // Partial backfill leaves empty cells until coverage_start/data_through fill in.
      const step = Math.max(60, props.coverage.bucket_seconds) * 1000
      const requestedStart = new Date(props.coverage.requested_start).getTime()
      const requestedEndRaw = props.coverage.requested_end
        ? new Date(props.coverage.requested_end).getTime()
        : NaN
      // Fallback for older payloads without requested_end.
      const dataThrough = new Date(props.coverage.data_through).getTime()
      const end =
        Number.isFinite(requestedEndRaw) && requestedEndRaw > requestedStart ? requestedEndRaw : dataThrough
      if (![requestedStart, end].every(Number.isFinite) || requestedStart >= end) return []
      const starts: string[] = []
      for (let cursor = Math.floor(requestedStart / step) * step; cursor < end; cursor += step) {
        starts.push(new Date(cursor).toISOString())
      }
      return starts
    })
    /** Visible bucket window after X zoom (cursor-centered), not always the tail. */
    const bucketStarts = computed(() => sliceByZoom(allBucketStarts.value, zoom.value))
    const tableStyle = computed(() => ({
      '--bucket-count': String(Math.max(1, bucketStarts.value.length)),
      minWidth: zoomed.value ? `calc(260px + ${pulseMinWidth.value})` : '0',
    }))
    const pulseMinWidth = computed(() => {
      const count = Math.max(1, bucketStarts.value.length)
      if (!zoomed.value) return '0px'
      // Zoom in = fewer columns + wider min cell (span shrinks → intensity grows).
      const intensity = Math.min(12, Math.round((1 - zoom.value.span) / 0.08))
      const width = 6 + intensity * 4
      const gap = intensity >= 4 ? 3 : 2
      return `${count * width + Math.max(0, count - 1) * gap}px`
    })
    const pulseStyle = computed(() => {
      const count = Math.max(1, bucketStarts.value.length)
      const intensity = zoomed.value ? Math.min(12, Math.round((1 - zoom.value.span) / 0.08)) : 0
      const gapPx = !zoomed.value ? (count > 24 ? 1 : 2) : intensity >= 4 ? 3 : 2
      const heightPx = 16
      // Unzoomed: equal flex fractions. Zoomed: enforce growing min width so blocks lengthen.
      const minCell = !zoomed.value ? '0' : `${6 + intensity * 4}px`
      return {
        gridTemplateColumns: `repeat(${count}, minmax(${minCell}, 1fr))`,
        gap: `${gapPx}px`,
        height: `${heightPx}px`,
        minWidth: pulseMinWidth.value,
      }
    })
    const axisStart = computed(() =>
      bucketStarts.value.length
        ? formatAxisTime(bucketStarts.value[0])
        : t('channelMonitorV2.trendView.pulse'),
    )
    const axisEnd = computed(() =>
      bucketStarts.value.length ? formatAxisTime(bucketStarts.value[bucketStarts.value.length - 1]) : '',
    )
    const bucketLabel = computed(() => {
      const minutes = props.coverage.bucket_seconds / 60
      if (minutes < 60) return t('channelMonitorV2.bucket.minutes', { count: minutes })
      const hours = minutes / 60
      if (hours < 24) return t('channelMonitorV2.bucket.hours', { count: hours })
      return t('channelMonitorV2.bucket.days', { count: hours / 24 })
    })

    /** Shared ISO start → column index for the visible window (rebuilt when zoom/coverage changes). */
    const bucketStartIndex = computed(() => {
      const map = new Map<string, number>()
      bucketStarts.value.forEach((start, index) => map.set(start, index))
      return map
    })

    /** Pre-aligned sparse slots per row so wheel zoom does not rebuild Maps every paint. */
    const alignedRows = computed(() => {
      const starts = bucketStarts.value
      const indexByStart = bucketStartIndex.value
      return props.rows.map((row) => {
        const slots: AlignedSlot[] = starts.map((start) => ({ start }))
        for (const bucket of row.buckets || []) {
          const key = new Date(bucket.bucket_start).toISOString()
          const index = indexByStart.get(key)
          if (index != null) slots[index] = { start: starts[index], bucket }
        }
        return { row, slots }
      })
    })

    function onMatrixWheel(event: WheelEvent) {
      const track = scrollRef.value
      const target = event.target as HTMLElement | null
      const pulse = target?.closest('.pulse-track') as HTMLElement | null
      const overMatrix = Boolean(target?.closest('.matrix-scroll'))
      // Plain vertical wheel over the matrix zooms X (narrower range → wider cells).
      // Shift+wheel or horizontal delta pans; leave non-matrix page scroll alone.
      const isPan = event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)
      if (!overMatrix && !pulse) return
      // When not zoomed and user scrolls vertically outside pulse, still zoom if over matrix body.
      if (!overMatrix && !isPan) return
      event.preventDefault()
      const ratioEl = pulse || track
      const ratio = clientXRatio(event.clientX, ratioEl)
      zoom.value = applyWheelZoom(zoom.value, event, ratio)
    }

    function resetMatrixZoom() {
      zoom.value = resetZoom()
    }

    watch(
      () => [
        props.coverage.requested_start,
        props.coverage.requested_end,
        props.coverage.coverage_start,
        props.coverage.data_through,
        props.coverage.bucket_seconds,
      ],
      () => {
        zoom.value = resetZoom()
      },
    )

    function cellClass(health: MonitorHealth, errorRate: number, requestCount: number): string {
      return errorRateClass(errorRate, health, requestCount)
    }

    function rowLabel(row: MonitorMatrixRow): string {
      const parts = [row.platform]
      if (row.group_name || row.group_id) parts.push(row.group_name || `#${row.group_id}`)
      if (row.model) parts.push(row.model === '__other__' ? t('channelMonitorV2.otherModels') : row.model)
      return parts.join(' / ')
    }

    function rowKey(row: MonitorMatrixRow): string {
      return [row.platform, row.group_id || '', row.model || ''].join(':')
    }

    function successRate(metrics: MonitorMetric): string {
      // Empty traffic: no request count and no throughput signal.
      // When throughput is hidden for privacy, still show success from error_rate.
      const noCount = metrics.request_count <= 0
      const noTP = (metrics.rpm || 0) <= 0 && (metrics.tpm || 0) <= 0
      if (noCount && noTP && props.showThroughput) return '-'
      return formatMonitorSuccessRateFromError(metrics.error_rate)
    }

    function formatScore(health: MonitorHealth): string {
      const score = healthModeScore(health, props.healthMode)
      if (score == null) return '—'
      return `${Math.round(score)}`
    }

    function bucketTooltip(bucket: MonitorMatrixBucket): string {
      return bucketTooltipLines(bucket).join('\n')
    }

    function bucketTooltipLines(bucket: MonitorMatrixBucket): string[] {
      const metrics = bucket.metrics
      const lines = [
        formatBucketRange(bucket.bucket_start),
        t('channelMonitorV2.matrix.scoreLine', { score: formatScore(bucket.health) }),
        t('channelMonitorV2.metrics.successRateValue', { value: successRate(metrics) }),
        t('channelMonitorV2.metrics.ttftValue', { value: latencyPrivacy(metrics.ttft) }),
      ]
      if (props.showThroughput) {
        lines.push(t('channelMonitorV2.metrics.tpsValue', { value: formatTps(metrics.tpm) }))
      }
      lines.push(
        t('channelMonitorV2.metrics.cacheRateValue', { value: formatPercent(metrics.cache_rate) }),
        t('channelMonitorV2.metrics.errorRateValue', { value: formatPercent(metrics.error_rate) }),
      )
      if (props.showThroughput) {
        lines.push(t('channelMonitorV2.metrics.rpmValue', { value: formatRate(metrics.rpm) }))
      }
      lines.push(t('channelMonitorV2.metrics.durationValue', { value: latencyPrivacy(metrics.duration) }))
      return lines
    }
    function emptyTooltipLines(start: string): string[] {
      return [formatBucketRange(start), t('channelMonitorV2.matrix.noTraffic')]
    }

    function showTooltip(event: MouseEvent | FocusEvent, slot: AlignedSlot) {
      floatingTooltip.lines = slot.bucket ? bucketTooltipLines(slot.bucket) : emptyTooltipLines(slot.start)
      floatingTooltip.visible = true
      positionTooltip(event)
    }

    function moveTooltip(event: MouseEvent) {
      if (!floatingTooltip.visible) return
      positionTooltip(event)
    }

    function hideTooltip() {
      floatingTooltip.visible = false
    }

    function positionTooltip(event: MouseEvent | FocusEvent) {
      if ('clientX' in event) {
        floatingTooltip.x = Math.min(window.innerWidth - 12, Math.max(12, event.clientX))
        floatingTooltip.y = Math.min(window.innerHeight - 12, Math.max(12, event.clientY)) - 12
        return
      }
      const target = event.target as HTMLElement | null
      const rect = target?.getBoundingClientRect()
      if (!rect) return
      floatingTooltip.x = rect.left + rect.width / 2
      floatingTooltip.y = rect.top - 10
    }

    function latencyPrivacy(metric: LatencyMetric) {
      return formatLatencyPrivacy(metric.p50_ms, metric.p90_ms, metric.avg_ms, metric.p95_ms)
    }

    function formatPercent(value: number) {
      return formatMonitorPercent(value)
    }

    function formatRate(value: number) {
      return formatMonitorThroughput(value)
    }

    function formatTps(tpm: number | null | undefined) {
      return formatMonitorTokensPerSecond(tpm)
    }

    function exactTps(tpm: number | null | undefined) {
      const tps = tokensPerSecondFromTpm(tpm)
      return Intl.NumberFormat(locale.value || undefined, { maximumFractionDigits: 3 }).format(tps)
    }

    function formatMs(value: number | null) {
      return formatMonitorMs(value)
    }

    function formatAxisTime(value: string) {
      return formatDateWithOptions(
        new Date(value),
        {
          month: '2-digit',
          day: '2-digit',
          hour: '2-digit',
          minute: '2-digit',
        },
        locale.value || undefined,
      )
    }

    function formatBucketRange(value: string) {
      const start = new Date(value)
      const end = new Date(start.getTime() + props.coverage.bucket_seconds * 1000)
      return `${formatAxisTime(start.toISOString())} - ${formatDateWithOptions(end, { hour: '2-digit', minute: '2-digit' }, locale.value || undefined)}`
    }

    const $ = ui.bindings({
      t,
      bucketLabel,
      zoomed,
      resetMatrixZoom,
      onMatrixWheel,
      tableStyle,
      axisStart,
      axisEnd,
      alignedRows,
      rowKey,
      rowLabel,
      cellClass,
      successRate,
      latencyPrivacy,
      formatMs,
      exactTps,
      formatTps,
      formatPercent,
      pulseStyle,
      bucketTooltip,
      formatBucketRange,
      showTooltip,
      moveTooltip,
      hideTooltip,
      formatScore,
      formatRate,
      floatingTooltip,
    })
    return () => (
      <section
        data-s-46aeb96ca=""
        className="features-channel-monitor-v2-relay-pulse-matrix__section card monitor-glass-card"
      >
        {
          <div
            data-s-46aeb96ca=""
            className="features-channel-monitor-v2-relay-pulse-matrix__panel card-header"
          >
            {
              <div data-s-46aeb96ca="" className="features-channel-monitor-v2-relay-pulse-matrix__panel-2">
                {
                  <h2 data-s-46aeb96ca="" className="features-channel-monitor-v2-relay-pulse-matrix__heading">
                    {
                      <span
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__text"
                        aria-hidden="true"
                      >
                        {<Icon {...ui.props({ 'data-s-46aeb96ca': '', name: 'grid', size: 'sm' })} />}
                      </span>
                    }{' '}
                    {ui.text($.t('channelMonitorV2.matrix.title'))}
                  </h2>
                }
                {
                  <p
                    data-s-46aeb96ca=""
                    className="features-channel-monitor-v2-relay-pulse-matrix__description"
                  >
                    {ui.text($.t('channelMonitorV2.matrix.description'))}
                  </p>
                }
              </div>
            }
            {
              <div data-s-46aeb96ca="" className="features-channel-monitor-v2-relay-pulse-matrix__panel-3">
                {
                  <LiquidBadge
                    data-s-46aeb96ca=""
                    size="sm" variant="secondary" className="features-channel-monitor-v2-relay-pulse-matrix__text-2"
                  >
                    {ui.text($.bucketLabel)}
                  </LiquidBadge>
                }
                {
                  <span
                    data-s-46aeb96ca=""
                    className="features-channel-monitor-v2-relay-pulse-matrix__text-3"
                  >
                    {ui.text($.t('channelMonitorV2.matrix.wheelZoomX'))}
                  </span>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-46aeb96ca': '',
                      variant: 'ghost',
                      type: 'button',
                      className: 'features-channel-monitor-v2-relay-pulse-matrix__action',
                      disabled: !$.zoomed,
                      onClick: $.resetMatrixZoom,
                    })}
                  >
                    {ui.text($.t('channelMonitorV2.matrix.resetZoom'))}
                  </LiquidButton>
                }
              </div>
            }
          </div>
        }
        {
          <div
            data-s-46aeb96ca=""
            className="features-channel-monitor-v2-relay-pulse-matrix__panel-4 card-body"
          >
            {ctx.props.rows.length ? (
              <div
                {...ui.dom({
                  'data-s-46aeb96ca': '',
                  ref: ctx.attach('scrollRef', scrollRef),
                  className: 'features-channel-monitor-v2-relay-pulse-matrix__panel-5 matrix-scroll',
                  onWheel: $.onMatrixWheel,
                })}
              >
                {
                  <div
                    {...ui.dom({
                      'data-s-46aeb96ca': '',
                      className: 'features-channel-monitor-v2-relay-pulse-matrix__panel-6 matrix-table',
                      style: $.tableStyle,
                    })}
                  >
                    {
                      <div
                        {...ui.dom({
                          'data-s-46aeb96ca': '',
                          className: [
                            'features-channel-monitor-v2-relay-pulse-matrix__panel-7 matrix-header matrix-row',
                            ctx.props.showThroughput ? 'matrix-row--with-tps' : '',
                          ],
                        })}
                      >
                        {<span data-s-46aeb96ca="">{ui.text($.t('channelMonitorV2.matrix.dimension'))}</span>}
                        {
                          <span data-s-46aeb96ca="">
                            {ui.text($.t('channelMonitorV2.metrics.successRate'))}
                          </span>
                        }
                        {<span data-s-46aeb96ca="">{ui.text($.t('channelMonitorV2.metrics.ttft'))}</span>}
                        {ctx.props.showThroughput ? (
                          <span data-s-46aeb96ca="">{ui.text($.t('channelMonitorV2.metrics.tps'))}</span>
                        ) : null}
                        {
                          <span data-s-46aeb96ca="">
                            {ui.text($.t('channelMonitorV2.metrics.cacheRate'))}
                          </span>
                        }
                        {
                          <span
                            data-s-46aeb96ca=""
                            className="features-channel-monitor-v2-relay-pulse-matrix__text-4 pulse-axis"
                          >
                            {
                              <i
                                data-s-46aeb96ca=""
                                className="features-channel-monitor-v2-relay-pulse-matrix__i"
                              >
                                {ui.text($.axisStart)}
                              </i>
                            }
                            {
                              <i
                                data-s-46aeb96ca=""
                                className="features-channel-monitor-v2-relay-pulse-matrix__i"
                              >
                                {ui.text($.axisEnd)}
                              </i>
                            }
                          </span>
                        }
                      </div>
                    }
                    {ui.list($.alignedRows, (entry) => (
                      <div
                        key={$.rowKey(entry.row)}
                        {...ui.dom({
                          'data-s-46aeb96ca': '',
                          className: [
                            'features-channel-monitor-v2-relay-pulse-matrix__panel-8 matrix-row',
                            ctx.props.showThroughput ? 'matrix-row--with-tps' : '',
                          ],
                        })}
                      >
                        {
                          <div
                            {...ui.dom({
                              'data-s-46aeb96ca': '',
                              className:
                                'features-channel-monitor-v2-relay-pulse-matrix__panel-9 dimension-cell',
                              title: $.rowLabel(entry.row),
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  'data-s-46aeb96ca': '',
                                  className: [
                                    'status-dot',
                                    $.cellClass(
                                      entry.row.health,
                                      entry.row.metrics.error_rate,
                                      entry.row.metrics.request_count,
                                    ),
                                  ],
                                })}
                              />
                            }
                            {
                              <strong
                                data-s-46aeb96ca=""
                                className="features-channel-monitor-v2-relay-pulse-matrix__strong"
                              >
                                {ui.text($.rowLabel(entry.row))}
                              </strong>
                            }
                          </div>
                        }
                        {
                          <strong
                            data-s-46aeb96ca=""
                            className="features-channel-monitor-v2-relay-pulse-matrix__strong-2 summary-value"
                          >
                            {ui.text($.successRate(entry.row.metrics))}
                          </strong>
                        }
                        {
                          <strong
                            {...ui.dom({
                              'data-s-46aeb96ca': '',
                              className:
                                'features-channel-monitor-v2-relay-pulse-matrix__strong-2 summary-value',
                              title: $.latencyPrivacy(entry.row.metrics.ttft),
                            })}
                          >
                            {ui.text($.formatMs(entry.row.metrics.ttft.p50_ms))}
                          </strong>
                        }
                        {ctx.props.showThroughput ? (
                          <strong
                            {...ui.dom({
                              'data-s-46aeb96ca': '',
                              className:
                                'features-channel-monitor-v2-relay-pulse-matrix__strong-2 summary-value',
                              title: $.exactTps(entry.row.metrics.tpm),
                            })}
                          >
                            {ui.text($.formatTps(entry.row.metrics.tpm))}
                          </strong>
                        ) : null}
                        {
                          <strong
                            data-s-46aeb96ca=""
                            className="features-channel-monitor-v2-relay-pulse-matrix__strong-2 summary-value"
                          >
                            {ui.text($.formatPercent(entry.row.metrics.cache_rate))}
                          </strong>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-46aeb96ca': '',
                              className:
                                'features-channel-monitor-v2-relay-pulse-matrix__panel-10 pulse-track',
                              style: $.pulseStyle,
                            })}
                          >
                            {ui.list(entry.slots, (slot) => (
                              <span
                                key={slot.start}
                                {...ui.dom({
                                  'data-s-46aeb96ca': '',
                                  className: [
                                    'features-channel-monitor-v2-relay-pulse-matrix__text-5 pulse-cell',
                                    [
                                      slot.bucket
                                        ? $.cellClass(
                                            slot.bucket.health,
                                            slot.bucket.metrics.error_rate,
                                            slot.bucket.metrics.request_count,
                                          )
                                        : 'health-unknown',
                                      slot.bucket ? 'has-data' : 'is-empty',
                                    ],
                                  ],
                                  tabIndex: '0',
                                  role: 'img',
                                  title: slot.bucket
                                    ? $.bucketTooltip(slot.bucket)
                                    : $.t('channelMonitorV2.matrix.noTrafficAt', {
                                        time: $.formatBucketRange(slot.start),
                                      }),
                                  'aria-label': slot.bucket
                                    ? $.bucketTooltip(slot.bucket)
                                    : $.t('channelMonitorV2.matrix.noTrafficAt', {
                                        time: $.formatBucketRange(slot.start),
                                      }),
                                  onMouseEnter: ($event: any) => {
                                    $.showTooltip($event, slot)
                                  },
                                  onMouseMove: ($event: any) => {
                                    $.moveTooltip($event)
                                  },
                                  onMouseLeave: $.hideTooltip,
                                  onFocus: ($event: any) => {
                                    $.showTooltip($event, slot)
                                  },
                                  onBlur: $.hideTooltip,
                                })}
                              >
                                {
                                  <span data-s-46aeb96ca="" className="pulse-tooltip" role="tooltip">
                                    {slot.bucket ? (
                                      <>
                                        {
                                          <span
                                            data-s-46aeb96ca=""
                                            className="pulse-tooltip-line pulse-tooltip-title"
                                          >
                                            {ui.text($.formatBucketRange(slot.start))}
                                          </span>
                                        }
                                        {
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.matrix.scoreLine', {
                                                score: $.formatScore(slot.bucket.health),
                                              }),
                                            )}
                                          </span>
                                        }
                                        {
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.metrics.successRateValue', {
                                                value: $.successRate(slot.bucket.metrics),
                                              }),
                                            )}
                                          </span>
                                        }
                                        {
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.metrics.ttftValue', {
                                                value: $.latencyPrivacy(slot.bucket.metrics.ttft),
                                              }),
                                            )}
                                          </span>
                                        }
                                        {ctx.props.showThroughput ? (
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.metrics.tpsValue', {
                                                value: $.formatTps(slot.bucket.metrics.tpm),
                                              }),
                                            )}
                                          </span>
                                        ) : null}
                                        {
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.metrics.cacheRateValue', {
                                                value: $.formatPercent(slot.bucket.metrics.cache_rate),
                                              }),
                                            )}
                                          </span>
                                        }
                                        {
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.metrics.errorRateValue', {
                                                value: $.formatPercent(slot.bucket.metrics.error_rate),
                                              }),
                                            )}
                                          </span>
                                        }
                                        {ctx.props.showThroughput ? (
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.metrics.rpmValue', {
                                                value: $.formatRate(slot.bucket.metrics.rpm),
                                              }),
                                            )}
                                          </span>
                                        ) : null}
                                        {
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text(
                                              $.t('channelMonitorV2.metrics.durationValue', {
                                                value: $.latencyPrivacy(slot.bucket.metrics.duration),
                                              }),
                                            )}
                                          </span>
                                        }
                                      </>
                                    ) : (
                                      <>
                                        {
                                          <span
                                            data-s-46aeb96ca=""
                                            className="pulse-tooltip-line pulse-tooltip-title"
                                          >
                                            {ui.text($.formatBucketRange(slot.start))}
                                          </span>
                                        }
                                        {
                                          <span data-s-46aeb96ca="" className="pulse-tooltip-line">
                                            {ui.text($.t('channelMonitorV2.matrix.noTraffic'))}
                                          </span>
                                        }
                                      </>
                                    )}
                                  </span>
                                }
                              </span>
                            ))}
                          </div>
                        }
                      </div>
                    ))}
                  </div>
                }
              </div>
            ) : (
              <div data-s-46aeb96ca="" className="features-channel-monitor-v2-relay-pulse-matrix__panel-11">
                {
                  <EmptyState
                    {...ui.props({
                      'data-s-46aeb96ca': '',
                      title: $.t('channelMonitorV2.matrix.emptyTitle'),
                      description: $.t('channelMonitorV2.empty.description'),
                    })}
                  />
                }
              </div>
            )}
            {
              <div
                {...ui.dom({
                  'data-s-46aeb96ca': '',
                  className: 'features-channel-monitor-v2-relay-pulse-matrix__panel-12',
                  'aria-label': $.t('channelMonitorV2.matrix.legendAria'),
                })}
              >
                {
                  <div
                    data-s-46aeb96ca=""
                    className="features-channel-monitor-v2-relay-pulse-matrix__panel-13"
                  >
                    {
                      <span
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__text-2"
                      >
                        {ui.text($.t('channelMonitorV2.matrix.good'))}
                      </span>
                    }
                    {
                      <div
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__panel-14 score-legend"
                      />
                    }
                    {
                      <span
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__text-2"
                      >
                        {ui.text($.t('channelMonitorV2.matrix.bad'))}
                      </span>
                    }
                  </div>
                }
                {
                  <div
                    data-s-46aeb96ca=""
                    className="features-channel-monitor-v2-relay-pulse-matrix__panel-15"
                  >
                    {
                      <span
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__text-6"
                      >
                        {<i data-s-46aeb96ca="" className="status-dot health-score10" />}
                        {ui.text($.t('channelMonitorV2.matrix.healthyLegend'))}
                      </span>
                    }
                    {
                      <span
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__text-6"
                      >
                        {<i data-s-46aeb96ca="" className="status-dot health-score6" />}
                        {ui.text($.t('channelMonitorV2.matrix.warningLegend'))}
                      </span>
                    }
                    {
                      <span
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__text-6"
                      >
                        {<i data-s-46aeb96ca="" className="status-dot health-score2" />}
                        {ui.text($.t('channelMonitorV2.matrix.criticalLegend'))}
                      </span>
                    }
                    {
                      <span
                        data-s-46aeb96ca=""
                        className="features-channel-monitor-v2-relay-pulse-matrix__text-6"
                      >
                        {<i data-s-46aeb96ca="" className="status-dot health-unknown" />}
                        {ui.text($.t('channelMonitorV2.matrix.unknownLegend'))}
                      </span>
                    }
                  </div>
                }
              </div>
            }
          </div>
        }
        {
          <ui.Portal {...ui.props({ 'data-s-46aeb96ca': '', to: 'body' })}>
            {$.floatingTooltip.visible ? (
              <div
                {...ui.dom({
                  'data-s-46aeb96ca': '',
                  className: 'matrix-floating-tooltip',
                  style: {
                    left: `${$.floatingTooltip.x}px`,
                    top: `${$.floatingTooltip.y}px`,
                  },
                  role: 'tooltip',
                })}
              >
                {ui.list($.floatingTooltip.lines, (line, index) => (
                  <span
                    key={`${index}:${line}`}
                    {...ui.dom({
                      'data-s-46aeb96ca': '',
                      className: [
                        'matrix-floating-tooltip-line',
                        index === 0 ? 'matrix-floating-tooltip-title' : '',
                      ],
                    })}
                  >
                    {ui.text(line)}
                  </span>
                ))}
              </div>
            ) : null}
          </ui.Portal>
        }
      </section>
    )
  },
)
