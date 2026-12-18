import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions, formatDateValue } from '@/utils/datetime'
import LoadingState from '@/components/common/LoadingState'
import { computed, onBeforeUnmount, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import PublicMonitorLayout from '@/components/layout/PublicMonitorLayout'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { extractApiErrorMessage } from '@/utils/apiError'
import {
  getMatrix,
  getPublicMatrix,
  type MonitorMatrixBucket,
  type MonitorMatrixRow,
} from '@/api/channelMonitorV2'
import './ChannelStatusCompactView.css'

import * as ui from '@/ui/view'

export default ui.view('ChannelStatusCompactView', [], [], [], (_ctx) => {
  type StatusIcon = 'checkCircle' | 'exclamationCircle' | 'xCircle' | 'clock'
  type HeatmapDay = { key: string; label: string; title: string }
  type HeatmapSlot = { index: number; label: string }
  type HeatmapEntry = { row: MonitorMatrixRow; bucketMap: Map<string, MonitorMatrixBucket> }

  const HEATMAP_DAY_COUNT = 14
  const HEATMAP_SLOT_COUNT = 12
  const HEATMAP_BUCKET_HOURS = 2

  const { t, locale } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const layoutComponent = computed(() => (authStore.isAuthenticated ? AppLayout : PublicMonitorLayout))
  const loading = ref(true)
  const rows = ref<MonitorMatrixRow[]>([])
  const heatmapAnchor = ref(new Date())
  const lastUpdated = ref<Date | null>(null)
  const floatingTooltip = reactive({
    visible: false,
    x: 0,
    y: 0,
    lines: [] as string[],
  })
  let controller: AbortController | null = null
  let refreshTimer: number | null = null

  function formatClock(value: Date): string {
    return formatDateWithOptions(
      value,
      {
        hour: '2-digit',
        minute: '2-digit',
        second: '2-digit',
      },
      locale.value || undefined,
    )
  }

  function localDateKey(date: Date): string {
    return formatDateValue(date, 'YYYY-MM-DD')
  }

  function formatHeatmapDay(date: Date): string {
    return formatDateWithOptions(
      date,
      {
        month: 'short',
        day: 'numeric',
      },
      locale.value || undefined,
    )
  }

  const heatmapDays = computed<HeatmapDay[]>(() => {
    const anchor = heatmapAnchor.value
    const anchorDay = new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate())
    return Array.from({ length: HEATMAP_DAY_COUNT }, (_, index) => {
      const date = new Date(anchorDay)
      date.setDate(anchorDay.getDate() - (HEATMAP_DAY_COUNT - 1 - index))
      return { key: localDateKey(date), label: String(date.getDate()), title: formatHeatmapDay(date) }
    })
  })

  const heatmapSlots = computed<HeatmapSlot[]>(() =>
    Array.from({ length: HEATMAP_SLOT_COUNT }, (_, index) => {
      const hour = index * HEATMAP_BUCKET_HOURS
      return {
        index,
        label: index % 2 === 0 ? `${String(hour).padStart(2, '0')}:00` : '',
      }
    }),
  )

  async function load() {
    controller?.abort()
    const request = new AbortController()
    controller = request
    loading.value = true
    try {
      const filter = { range: '14d' as const, platforms: [], groupIds: [], models: [] }
      const result = authStore.isAdmin
        ? await getMatrix(filter, 'platform_group', true, request.signal)
        : await getPublicMatrix(filter, 'platform_group', request.signal)
      if (controller !== request) return
      rows.value = (result.items || []).filter((row) => Boolean(row.group_id))
      heatmapAnchor.value = new Date()
      lastUpdated.value = new Date()
    } catch (error) {
      const reason = error as { name?: string; code?: string }
      if (reason.name !== 'AbortError' && reason.name !== 'CanceledError' && reason.code !== 'ERR_CANCELED') {
        appStore.showError(extractApiErrorMessage(error, t('channelMonitorV2.compact.loadFailed')))
      }
    } finally {
      if (controller === request) {
        controller = null
        loading.value = false
      }
    }
  }

  function rowKey(row: MonitorMatrixRow): string {
    return `${row.platform}:${row.group_id || row.group_name || ''}`
  }

  function buildBucketMap(row: MonitorMatrixRow): Map<string, MonitorMatrixBucket> {
    const result = new Map<string, MonitorMatrixBucket>()
    for (const bucket of row.buckets || []) {
      const date = new Date(bucket.bucket_start)
      if (!Number.isFinite(date.getTime())) continue
      const slotIndex = Math.floor(date.getHours() / HEATMAP_BUCKET_HOURS)
      result.set(`${localDateKey(date)}:${slotIndex}`, bucket)
    }
    return result
  }

  const heatmapRows = computed<HeatmapEntry[]>(() =>
    rows.value.map((row) => ({
      row,
      bucketMap: buildBucketMap(row),
    })),
  )

  function bucketFor(
    entry: HeatmapEntry,
    dayKey: string,
    slotIndex: number,
  ): MonitorMatrixBucket | undefined {
    return entry.bucketMap.get(`${dayKey}:${slotIndex}`)
  }

  function heatmapSlotStart(dayKey: string, slotIndex: number): Date {
    const [year, month, day] = dayKey.split('-').map(Number)
    return new Date(year, month - 1, day, slotIndex * HEATMAP_BUCKET_HOURS)
  }

  function hasBucketTraffic(bucket: MonitorMatrixBucket): boolean {
    const metrics = bucket.metrics
    return Boolean(
      metrics.request_count > 0 ||
      metrics.error_requests > 0 ||
      metrics.rpm > 0 ||
      metrics.tpm > 0 ||
      metrics.error_rate > 0,
    )
  }

  function hasData(row: MonitorMatrixRow): boolean {
    return row.metrics.request_count > 0 || (row.buckets || []).some(hasBucketTraffic)
  }

  function normalizedErrorRate(value: number | null | undefined): number {
    const rate = Number(value)
    if (!Number.isFinite(rate)) return 0
    return Math.max(0, Math.min(1, rate))
  }

  function formatErrorRate(value: number): string {
    const percent = normalizedErrorRate(value) * 100
    const fractionDigits = percent > 0 && percent < 1 ? 2 : 1
    return new Intl.NumberFormat(locale.value || undefined, {
      minimumFractionDigits: fractionDigits,
      maximumFractionDigits: fractionDigits,
    }).format(percent)
  }

  function errorRateLabel(row: MonitorMatrixRow): string {
    if (!hasData(row)) return t('channelMonitorV2.compact.noData')
    return t('channelMonitorV2.compact.errorRate', { value: formatErrorRate(row.metrics.error_rate) })
  }

  function statusIcon(row: MonitorMatrixRow): StatusIcon {
    const rate = hasData(row) ? normalizedErrorRate(row.metrics.error_rate) : null
    if (rate == null) return 'clock'
    if (rate <= 0.01) return 'checkCircle'
    if (rate <= 0.05) return 'exclamationCircle'
    return 'xCircle'
  }

  function statusClass(row: MonitorMatrixRow): string {
    return errorRateClass(hasData(row) ? row.metrics.error_rate : null)
  }

  function bucketClass(bucket?: MonitorMatrixBucket): string {
    if (!bucket || !hasBucketTraffic(bucket)) return 'error-band-unknown'
    return errorRateClass(bucket.metrics.error_rate)
  }

  function errorRateClass(value: number | null | undefined): string {
    if (value == null || !Number.isFinite(Number(value))) return 'error-band-unknown'
    const rate = normalizedErrorRate(value)
    if (rate <= 0.005) return 'error-band-0'
    if (rate <= 0.01) return 'error-band-1'
    if (rate <= 0.03) return 'error-band-2'
    if (rate <= 0.05) return 'error-band-3'
    if (rate <= 0.1) return 'error-band-4'
    if (rate <= 0.2) return 'error-band-5'
    if (rate <= 0.35) return 'error-band-6'
    return 'error-band-7'
  }

  function format24Hour(date: Date): string {
    return formatDateValue(date, 'HH:mm')
  }

  function formatBucketRange(start: Date): string {
    const end = new Date(start.getTime() + HEATMAP_BUCKET_HOURS * 60 * 60 * 1000)
    return `${formatHeatmapDay(start)} ${format24Hour(start)}-${format24Hour(end)}`
  }

  function formatCount(value: number): string {
    return new Intl.NumberFormat(locale.value || undefined, {
      maximumFractionDigits: 0,
    }).format(value)
  }

  function bucketTooltipLines(start: Date, bucket?: MonitorMatrixBucket): string[] {
    const time = formatBucketRange(start)
    if (!bucket) return [time, t('channelMonitorV2.compact.noTraffic')]

    const metrics = bucket.metrics
    const lines = [
      time,
      t('channelMonitorV2.compact.tooltipErrorRate', { value: formatErrorRate(metrics.error_rate) }),
    ]
    if (metrics.request_count > 0) {
      lines.push(t('channelMonitorV2.compact.requestCount', { value: formatCount(metrics.request_count) }))
    }
    if (metrics.error_requests > 0) {
      lines.push(t('channelMonitorV2.compact.errorRequests', { value: formatCount(metrics.error_requests) }))
    }
    if (metrics.request_count > 0) {
      const successRate = metrics.success_requests / metrics.request_count
      lines.push(
        t('channelMonitorV2.metrics.successRateValue', { value: formatErrorRate(successRate) + '%' }),
      )
    }
    return lines
  }

  function cellTooltipLabel(entry: HeatmapEntry, dayKey: string, slotIndex: number): string {
    return bucketTooltipLines(heatmapSlotStart(dayKey, slotIndex), bucketFor(entry, dayKey, slotIndex)).join(
      '\n',
    )
  }

  function showTooltip(
    event: MouseEvent | FocusEvent,
    entry: HeatmapEntry,
    dayKey: string,
    slotIndex: number,
  ) {
    floatingTooltip.lines = bucketTooltipLines(
      heatmapSlotStart(dayKey, slotIndex),
      bucketFor(entry, dayKey, slotIndex),
    )
    floatingTooltip.visible = true
    positionTooltip(event)
  }

  function moveTooltip(event: MouseEvent) {
    if (floatingTooltip.visible) positionTooltip(event)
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

  function platformLabel(platform: string): string {
    return (
      (
        {
          anthropic: 'Claude',
          openai: 'OpenAI',
          grok: 'Grok',
          kimi: 'Kimi',
          zhipu: 'Zhipu',
          deepseek: 'DeepSeek',
          minimax: 'MiniMax',
        } as Record<string, string>
      )[platform] || platform
    )
  }

  function formatMultiplier(value: number | undefined): string {
    const multiplier = Number(value)
    if (!Number.isFinite(multiplier)) return '1.00'
    return multiplier.toFixed(2)
  }

  onMounted(() => {
    void load()
    refreshTimer = window.setInterval(() => void load(), 60_000)
  })

  onBeforeUnmount(() => {
    controller?.abort()
    if (refreshTimer) window.clearInterval(refreshTimer)
  })

  const $ = ui.bindings({
    layoutComponent,
    t,
    formatClock,
    lastUpdated,
    loading,
    load,
    rows,
    heatmapRows,
    rowKey,
    statusIcon,
    statusClass,
    platformLabel,
    formatMultiplier,
    errorRateLabel,
    heatmapDays,
    heatmapSlots,
    bucketClass,
    bucketFor,
    cellTooltipLabel,
    showTooltip,
    moveTooltip,
    hideTooltip,
    floatingTooltip,
  })
  return () => (
    <ui.Dynamic {...ui.props({ 'data-s-3650f4355': '', is: $.layoutComponent })}>
      {
        <div data-s-3650f4355="" className="channel-status-compact page-shell--wide">
          {
            <section data-s-3650f4355="" className="channel-status-compact__head card">
              {
                <div data-s-3650f4355="" className="channel-status-compact__head-main">
                  {
                    <span data-s-3650f4355="" className="channel-status-compact__head-icon">
                      {<Icon {...ui.props({ 'data-s-3650f4355': '', name: 'chartBar', size: 'md' })} />}
                    </span>
                  }
                  {
                    <div data-s-3650f4355="">
                      {
                        <h1 data-s-3650f4355="" className="channel-status-compact__title">
                          {ui.text($.t('channelMonitorV2.compact.pageTitle'))}
                        </h1>
                      }
                      {
                        <p data-s-3650f4355="" className="channel-status-compact__description">
                          {ui.text($.t('channelMonitorV2.compact.pageDescription'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-3650f4355="" className="channel-status-compact__head-meta">
                  {
                    <div data-s-3650f4355="" className="channel-status-compact__updated">
                      {$.lastUpdated ? (
                        <span data-s-3650f4355="">
                          {ui.text(
                            $.t('channelMonitorV2.updatedTo', {
                              time: $.formatClock($.lastUpdated),
                            }),
                          )}
                        </span>
                      ) : (
                        <span data-s-3650f4355="">{ui.text($.t('common.loading'))}</span>
                      )}
                      {
                        <small data-s-3650f4355="">
                          {ui.text($.t('channelMonitorV2.compact.autoRefresh'))}
                        </small>
                      }
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-3650f4355': '',
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary btn-icon',
                        title: $.t('common.refresh'),
                        disabled: $.loading,
                        onClick: () => {
                          $.load()
                        },
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-3650f4355': '',
                            name: 'refresh',
                            size: 'sm',
                            className: $.loading ? 'channel-status-compact__spin' : '',
                          })}
                        />
                      }
                    </LiquidButton>
                  }
                </div>
              }
            </section>
          }
          {$.loading && $.rows.length === 0 ? (
            <LoadingState
              {...ui.props({
                'data-s-3650f4355': '',
                variant: 'section',
                className: 'channel-status-compact__loading',
              })}
            />
          ) : $.rows.length ? (
            <section data-s-3650f4355="" className="channel-status-compact__list" aria-live="polite">
              {ui.list($.heatmapRows, (entry) => (
                <article
                  key={$.rowKey(entry.row)}
                  data-s-3650f4355=""
                  className="channel-status-compact__card"
                >
                  {
                    <header data-s-3650f4355="" className="channel-status-compact__header">
                      {
                        <div data-s-3650f4355="" className="channel-status-compact__identity">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-3650f4355': '',
                                name: $.statusIcon(entry.row),
                                size: 'sm',
                                className: ['channel-status-compact__status-icon', $.statusClass(entry.row)],
                              })}
                            />
                          }
                          {
                            <strong data-s-3650f4355="">
                              {ui.text(entry.row.group_name || $.t('channelMonitorV2.compact.unnamedGroup'))}
                            </strong>
                          }
                          {
                            <span data-s-3650f4355="" aria-hidden="true">
                              {'/'}
                            </span>
                          }
                          {<span data-s-3650f4355="">{ui.text($.platformLabel(entry.row.platform))}</span>}
                          {
                            <span data-s-3650f4355="" className="channel-status-compact__multiplier">
                              {'×'}
                              {ui.text($.formatMultiplier(entry.row.rate_multiplier))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <span data-s-3650f4355="" className="channel-status-compact__error-rate">
                          {ui.text($.errorRateLabel(entry.row))}
                        </span>
                      }
                    </header>
                  }
                  {
                    <div data-s-3650f4355="" className="channel-status-compact__axis" aria-hidden="true">
                      {<span data-s-3650f4355="" className="channel-status-compact__axis-spacer" />}
                      {
                        <div data-s-3650f4355="" className="channel-status-compact__day-labels">
                          {ui.list($.heatmapDays, (day) => (
                            <span key={day.key} {...ui.dom({ 'data-s-3650f4355': '', title: day.title })}>
                              {ui.text(day.label)}
                            </span>
                          ))}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-3650f4355': '',
                        className: 'channel-status-compact__heatmap',
                        role: 'img',
                        'aria-label': $.t('channelMonitorV2.compact.timelineAria', {
                          group: entry.row.group_name || $.t('channelMonitorV2.compact.unnamedGroup'),
                        }),
                      })}
                    >
                      {ui.list($.heatmapSlots, (slot) => (
                        <div
                          key={slot.index}
                          data-s-3650f4355=""
                          className="channel-status-compact__heatmap-row"
                        >
                          {
                            <span data-s-3650f4355="" className="channel-status-compact__time-label">
                              {ui.text(slot.label)}
                            </span>
                          }
                          {
                            <div data-s-3650f4355="" className="channel-status-compact__cells">
                              {ui.list($.heatmapDays, (day) => (
                                <span
                                  key={`${day.key}:${slot.index}`}
                                  {...ui.dom({
                                    'data-s-3650f4355': '',
                                    className: [
                                      'channel-status-compact__cell',
                                      $.bucketClass($.bucketFor(entry, day.key, slot.index)),
                                    ],
                                    title: $.cellTooltipLabel(entry, day.key, slot.index),
                                    'aria-label': $.cellTooltipLabel(entry, day.key, slot.index),
                                    tabIndex: '0',
                                    role: 'img',
                                    onMouseEnter: ($event: any) => {
                                      $.showTooltip($event, entry, day.key, slot.index)
                                    },
                                    onMouseMove: $.moveTooltip,
                                    onMouseLeave: $.hideTooltip,
                                    onFocus: ($event: any) => {
                                      $.showTooltip($event, entry, day.key, slot.index)
                                    },
                                    onBlur: $.hideTooltip,
                                    onKeyDown: ui.event(['esc'], $.hideTooltip),
                                  })}
                                />
                              ))}
                            </div>
                          }
                        </div>
                      ))}
                    </div>
                  }
                </article>
              ))}
              {
                <div
                  {...ui.dom({
                    'data-s-3650f4355': '',
                    className: 'channel-status-compact__legend',
                    'aria-label': $.t('channelMonitorV2.compact.legendAria'),
                  })}
                >
                  {
                    <span data-s-3650f4355="" className="channel-status-compact__legend-label">
                      {ui.text($.t('channelMonitorV2.compact.legendLowError'))}
                    </span>
                  }
                  {
                    <span
                      data-s-3650f4355=""
                      className="channel-status-compact__legend-scale"
                      aria-hidden="true"
                    >
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-0" />}
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-1" />}
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-2" />}
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-3" />}
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-4" />}
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-5" />}
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-6" />}
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-7" />}
                    </span>
                  }
                  {
                    <span data-s-3650f4355="" className="channel-status-compact__legend-label">
                      {ui.text($.t('channelMonitorV2.compact.legendHighError'))}
                    </span>
                  }
                  {
                    <span data-s-3650f4355="" className="channel-status-compact__legend-unknown">
                      {<i data-s-3650f4355="" className="channel-status-compact__dot error-band-unknown" />}{' '}
                      {ui.text($.t('channelMonitorV2.compact.legendUnknown'))}
                    </span>
                  }
                </div>
              }
            </section>
          ) : (
            <div data-s-3650f4355="" className="channel-status-compact__empty card">
              {<Icon {...ui.props({ 'data-s-3650f4355': '', name: 'chart', size: 'lg' })} />}
              {<strong data-s-3650f4355="">{ui.text($.t('channelMonitorV2.compact.emptyTitle'))}</strong>}
              {<p data-s-3650f4355="">{ui.text($.t('channelMonitorV2.compact.emptyDescription'))}</p>}
            </div>
          )}
          {
            <ui.Portal {...ui.props({ 'data-s-3650f4355': '', to: 'body' })}>
              {$.floatingTooltip.visible ? (
                <div
                  {...ui.dom({
                    'data-s-3650f4355': '',
                    className: 'channel-status-compact__floating-tooltip',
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
                        'data-s-3650f4355': '',
                        className: [
                          'channel-status-compact__tooltip-line',
                          index === 0 ? 'channel-status-compact__tooltip-title' : '',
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
        </div>
      }
    </ui.Dynamic>
  )
})
