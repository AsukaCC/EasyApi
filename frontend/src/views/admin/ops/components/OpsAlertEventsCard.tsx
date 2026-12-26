import { useListColumns } from '@/composables/useListColumns'
import { gatewayPaths } from '@/router/gateway'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import DataTable from '@/components/common/DataTable'
import type { Column } from '@/components/common/types'
import { computed, onMounted, onBeforeUnmount, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import Select from '@/components/common/Select'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import { opsAPI, type AlertEventsQuery } from '@/api/admin/ops'
import type { AlertEvent } from '../types'
import { formatDateTime } from '../utils/opsFormatters'

import * as ui from '@/ui/view'

export default ui.view('OpsAlertEventsCard', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const PAGE_SIZE = 10

  const loading = ref(false)
  const loadingMore = ref(false)
  const events = ref<AlertEvent[]>([])
  const hasMore = ref(true)
  let listRequestId = 0
  onBeforeUnmount(() => {
    listRequestId++
  })

  // Detail modal
  const showDetail = ref(false)
  const selected = ref<AlertEvent | null>(null)
  const detailLoading = ref(false)
  const detailActionLoading = ref(false)
  const historyLoading = ref(false)
  const history = ref<AlertEvent[]>([])
  const historyRange = ref('7d')
  const historyRangeOptions = computed(() => [
    { value: '7d', label: t('admin.ops.timeRange.7d') },
    { value: '30d', label: t('admin.ops.timeRange.30d') },
  ])

  const silenceDuration = ref('1h')
  const silenceDurationOptions = computed(() => [
    { value: '1h', label: t('admin.ops.timeRange.1h') },
    { value: '24h', label: t('admin.ops.timeRange.24h') },
    { value: '7d', label: t('admin.ops.timeRange.7d') },
  ])

  // Filters
  const timeRange = ref('24h')
  const timeRangeOptions = computed(() => [
    { value: '5m', label: t('admin.ops.timeRange.5m') },
    { value: '30m', label: t('admin.ops.timeRange.30m') },
    { value: '1h', label: t('admin.ops.timeRange.1h') },
    { value: '6h', label: t('admin.ops.timeRange.6h') },
    { value: '24h', label: t('admin.ops.timeRange.24h') },
    { value: '7d', label: t('admin.ops.timeRange.7d') },
    { value: '30d', label: t('admin.ops.timeRange.30d') },
  ])

  const severity = ref<string>('')
  const severityOptions = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'P0', label: 'P0' },
    { value: 'P1', label: 'P1' },
    { value: 'P2', label: 'P2' },
    { value: 'P3', label: 'P3' },
  ])

  const status = ref<string>('')
  const statusOptions = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'firing', label: t('admin.ops.alertEvents.status.firing') },
    { value: 'resolved', label: t('admin.ops.alertEvents.status.resolved') },
    { value: 'manual_resolved', label: t('admin.ops.alertEvents.status.manualResolved') },
  ])

  const emailSent = ref<string>('')
  const emailSentOptions = computed(() => [
    { value: '', label: t('common.all') },
    { value: 'true', label: t('admin.ops.alertEvents.table.emailSent') },
    { value: 'false', label: t('admin.ops.alertEvents.table.emailIgnored') },
  ])

  function buildQuery(overrides: Partial<AlertEventsQuery> = {}): AlertEventsQuery {
    const q: AlertEventsQuery = {
      limit: PAGE_SIZE,
      time_range: timeRange.value,
    }
    if (severity.value) q.severity = severity.value
    if (status.value) q.status = status.value
    if (emailSent.value === 'true') q.email_sent = true
    if (emailSent.value === 'false') q.email_sent = false
    return { ...q, ...overrides }
  }

  async function loadFirstPage() {
    const requestId = ++listRequestId
    loadingMore.value = false
    loading.value = true
    try {
      const data = await opsAPI.listAlertEvents(buildQuery())
      if (requestId !== listRequestId) return
      events.value = data
      hasMore.value = data.length === PAGE_SIZE
    } catch (err: any) {
      if (requestId !== listRequestId) return
      console.error('[OpsAlertEventsCard] Failed to load alert events', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.alertEvents.loadFailed'))
      events.value = []
      hasMore.value = false
    } finally {
      if (requestId === listRequestId) loading.value = false
    }
  }

  async function loadMore() {
    if (loadingMore.value || loading.value) return
    if (!hasMore.value) return
    const last = events.value[events.value.length - 1]
    if (!last) return

    const requestId = listRequestId
    loadingMore.value = true
    try {
      const data = await opsAPI.listAlertEvents(
        buildQuery({ before_fired_at: last.fired_at || last.created_at, before_id: last.id }),
      )
      if (requestId !== listRequestId) return
      if (!data.length) {
        hasMore.value = false
        return
      }
      events.value = [...events.value, ...data]
      if (data.length < PAGE_SIZE) hasMore.value = false
    } catch (err: any) {
      if (requestId !== listRequestId) return
      console.error('[OpsAlertEventsCard] Failed to load more alert events', err)
      hasMore.value = false
    } finally {
      if (requestId === listRequestId) loadingMore.value = false
    }
  }

  function onScroll(e: React.UIEvent<HTMLDivElement>) {
    const el = e.target
    if (!(el instanceof HTMLElement) || el.scrollHeight <= el.clientHeight) return
    const nearBottom = el.scrollTop + el.clientHeight >= el.scrollHeight - 120
    if (nearBottom) loadMore()
  }

  function getDimensionString(event: AlertEvent | null | undefined, key: string): string {
    const v = event?.dimensions?.[key]
    if (v == null) return ''
    if (typeof v === 'string') return v
    if (typeof v === 'number' || typeof v === 'boolean') return String(v)
    return ''
  }

  function formatDurationMs(ms: number): string {
    const safe = Math.max(0, Math.floor(ms))
    const sec = Math.floor(safe / 1000)
    if (sec < 60) return `${sec}s`
    const min = Math.floor(sec / 60)
    if (min < 60) return `${min}m`
    const hr = Math.floor(min / 60)
    if (hr < 24) return `${hr}h`
    const day = Math.floor(hr / 24)
    return `${day}d`
  }

  function formatDurationLabel(event: AlertEvent): string {
    const firedAt = new Date(event.fired_at || event.created_at)
    if (Number.isNaN(firedAt.getTime())) return '-'
    const resolvedAtStr = event.resolved_at || null
    const status = String(event.status || '')
      .trim()
      .toLowerCase()

    if (resolvedAtStr) {
      const resolvedAt = new Date(resolvedAtStr)
      if (!Number.isNaN(resolvedAt.getTime())) {
        const ms = resolvedAt.getTime() - firedAt.getTime()
        const prefix =
          status === 'manual_resolved'
            ? t('admin.ops.alertEvents.status.manualResolved')
            : t('admin.ops.alertEvents.status.resolved')
        return `${prefix} ${formatDurationMs(ms)}`
      }
    }

    const now = Date.now()
    const ms = now - firedAt.getTime()
    return `${t('admin.ops.alertEvents.status.firing')} ${formatDurationMs(ms)}`
  }

  function formatDimensionsSummary(event: AlertEvent): string {
    const parts: string[] = []
    const platform = getDimensionString(event, 'platform')
    if (platform) parts.push(`platform=${platform}`)
    const groupId = event.dimensions?.group_id
    if (groupId != null && groupId !== '') parts.push(`group_id=${String(groupId)}`)
    const region = getDimensionString(event, 'region')
    if (region) parts.push(`region=${region}`)
    return parts.length ? parts.join(' ') : '-'
  }

  function closeDetail() {
    showDetail.value = false
    selected.value = null
    history.value = []
  }

  async function openDetail(row: AlertEvent) {
    showDetail.value = true
    selected.value = row
    detailLoading.value = true
    historyLoading.value = true

    try {
      const detail = await opsAPI.getAlertEvent(row.id)
      selected.value = detail
    } catch (err: any) {
      console.error('[OpsAlertEventsCard] Failed to load alert detail', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.alertEvents.detail.loadFailed'))
    } finally {
      detailLoading.value = false
    }

    await loadHistory()
  }

  async function loadHistory() {
    const ev = selected.value
    if (!ev) {
      history.value = []
      historyLoading.value = false
      return
    }

    historyLoading.value = true
    try {
      const platform = getDimensionString(ev, 'platform')
      const groupIdRaw = ev.dimensions?.group_id
      const groupId = typeof groupIdRaw === 'string' && groupIdRaw ? groupIdRaw : undefined

      const items = await opsAPI.listAlertEvents({
        limit: 20,
        time_range: historyRange.value,
        platform: platform || undefined,
        group_id: groupId,
        status: '',
      })

      // Best-effort: narrow to same rule_id + dimensions
      history.value = items.filter((it) => {
        if (it.rule_id !== ev.rule_id) return false
        const p1 = getDimensionString(it, 'platform')
        const p2 = getDimensionString(ev, 'platform')
        if ((p1 || '') !== (p2 || '')) return false
        const g1 = it.dimensions?.group_id
        const g2 = ev.dimensions?.group_id
        return (g1 ?? null) === (g2 ?? null)
      })
    } catch (err: any) {
      console.error('[OpsAlertEventsCard] Failed to load alert history', err)
      history.value = []
    } finally {
      historyLoading.value = false
    }
  }

  function durationToUntilRFC3339(duration: string): string {
    const now = Date.now()
    if (duration === '1h') return new Date(now + 60 * 60 * 1000).toISOString()
    if (duration === '24h') return new Date(now + 24 * 60 * 60 * 1000).toISOString()
    if (duration === '7d') return new Date(now + 7 * 24 * 60 * 60 * 1000).toISOString()
    return new Date(now + 60 * 60 * 1000).toISOString()
  }

  async function silenceAlert() {
    const ev = selected.value
    if (!ev) return
    if (detailActionLoading.value) return
    detailActionLoading.value = true
    try {
      const platform = getDimensionString(ev, 'platform')
      const groupIdRaw = ev.dimensions?.group_id
      const groupId = typeof groupIdRaw === 'string' && groupIdRaw ? groupIdRaw : null
      const region = getDimensionString(ev, 'region') || null

      await opsAPI.createAlertSilence({
        rule_id: ev.rule_id,
        platform: platform || '',
        group_id: groupId ?? undefined,
        region: region ?? undefined,
        until: durationToUntilRFC3339(silenceDuration.value),
        reason: `silence from UI (${silenceDuration.value})`,
      })

      appStore.showSuccess(t('admin.ops.alertEvents.detail.silenceSuccess'))
    } catch (err: any) {
      console.error('[OpsAlertEventsCard] Failed to silence alert', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.alertEvents.detail.silenceFailed'))
    } finally {
      detailActionLoading.value = false
    }
  }

  async function manualResolve() {
    if (!selected.value) return
    if (detailActionLoading.value) return
    detailActionLoading.value = true
    try {
      await opsAPI.updateAlertEventStatus(selected.value.id, 'manual_resolved')
      appStore.showSuccess(t('admin.ops.alertEvents.detail.manualResolvedSuccess'))

      // Refresh detail + first page to reflect new status
      const detail = await opsAPI.getAlertEvent(selected.value.id)
      selected.value = detail
      await loadFirstPage()
      await loadHistory()
    } catch (err: any) {
      console.error('[OpsAlertEventsCard] Failed to resolve alert', err)
      appStore.showError(
        err?.response?.data?.detail || t('admin.ops.alertEvents.detail.manualResolvedFailed'),
      )
    } finally {
      detailActionLoading.value = false
    }
  }

  onMounted(() => {
    loadFirstPage()
  })

  watch([timeRange, severity, status, emailSent], () => {
    events.value = []
    hasMore.value = true
    loadFirstPage()
  })

  watch(historyRange, () => {
    if (showDetail.value) loadHistory()
  })

  function severityBadgeClass(severity: string | undefined): string {
    const s = String(severity || '')
      .trim()
      .toLowerCase()
    if (s === 'p0' || s === 'critical') return 'views-admin-ops-components-ops-alert-events-card__state'
    if (s === 'p1' || s === 'warning') return 'views-admin-ops-components-ops-alert-events-card__state-2'
    if (s === 'p2' || s === 'info') return 'views-admin-ops-components-ops-alert-events-card__state-3'
    if (s === 'p3') return 'views-admin-ops-components-ops-alert-events-card__state-4'
    return 'views-admin-ops-components-ops-alert-events-card__state-4'
  }

  function statusBadgeClass(status: string | undefined): string {
    const s = String(status || '')
      .trim()
      .toLowerCase()
    if (s === 'firing') return 'views-admin-ops-components-ops-alert-events-card__state-5'
    if (s === 'resolved') return 'views-admin-ops-components-ops-alert-events-card__state-6'
    if (s === 'manual_resolved') return 'views-admin-ops-components-ops-alert-events-card__state-7'
    return 'views-admin-ops-components-ops-alert-events-card__state-8'
  }

  function formatStatusLabel(status: string | undefined): string {
    const s = String(status || '')
      .trim()
      .toLowerCase()
    if (!s) return '-'
    if (s === 'firing') return t('admin.ops.alertEvents.status.firing')
    if (s === 'resolved') return t('admin.ops.alertEvents.status.resolved')
    if (s === 'manual_resolved') return t('admin.ops.alertEvents.status.manualResolved')
    return s.toUpperCase()
  }

  const allColumns = computed<Column[]>(() => [
    { key: 'fired_at', label: t('admin.ops.alertEvents.table.time') },
    { key: 'severity', label: t('admin.ops.alertEvents.table.severity') },
    { key: 'platform', label: t('admin.ops.alertEvents.table.platform') },
    { key: 'rule_id', label: t('admin.ops.alertEvents.table.ruleId') },
    { key: 'title', label: t('admin.ops.alertEvents.table.title') },
    { key: 'duration', label: t('admin.ops.alertEvents.table.duration') },
    { key: 'dimensions', label: t('admin.ops.alertEvents.table.dimensions') },
    { key: 'email', label: t('admin.ops.alertEvents.table.email') },
  ])
  const columnSettings = useListColumns('alert-events', () => allColumns.value, ['title'])
  const { columns } = columnSettings

  const $ = ui.bindings({
    t,
    timeRange,
    timeRangeOptions,
    severity,
    severityOptions,
    status,
    statusOptions,
    emailSent,
    emailSentOptions,
    loading,
    loadFirstPage,
    columns,
    events,
    openDetail,
    severityBadgeClass,
    statusBadgeClass,
    formatStatusLabel,
    formatDateTime,
    formatDurationLabel,
    formatDimensionsSummary,
    getDimensionString,
    loadingMore,
    hasMore,
    showDetail,
    closeDetail,
    detailLoading,
    selected,
    silenceDuration,
    silenceDurationOptions,
    detailActionLoading,
    silenceAlert,
    manualResolve,
    historyRange,
    historyRangeOptions,
    historyLoading,
    history,
  })
  return () => (
    <div className="views-admin-ops-components-ops-alert-events-card__panel card-body">
      {
        <div className="views-admin-ops-components-ops-alert-events-card__panel-2">
          {
            <div>
              {
                <h3 className="views-admin-ops-components-ops-alert-events-card__heading">
                  {ui.text($.t('admin.ops.alertEvents.title'))}
                </h3>
              }
              {
                <p className="views-admin-ops-components-ops-alert-events-card__description">
                  {ui.text($.t('admin.ops.alertEvents.description'))}
                </p>
              }
            </div>
          }
          {
            <div className="views-admin-ops-components-ops-alert-events-card__panel-3">
              {
                <Select
                  {...ui.props({
                    modelValue: $.timeRange,
                    options: $.timeRangeOptions,
                    className: 'views-admin-ops-components-ops-alert-events-card__field',
                    onChange: ($event: any) => {
                      $.timeRange = String($event || '24h')
                    },
                  })}
                />
              }
              {
                <Select
                  {...ui.props({
                    modelValue: $.severity,
                    options: $.severityOptions,
                    className: 'views-admin-ops-components-ops-alert-events-card__field-2',
                    onChange: ($event: any) => {
                      $.severity = String($event || '')
                    },
                  })}
                />
              }
              {
                <Select
                  {...ui.props({
                    modelValue: $.status,
                    options: $.statusOptions,
                    className: 'views-admin-ops-components-ops-alert-events-card__field-3',
                    onChange: ($event: any) => {
                      $.status = String($event || '')
                    },
                  })}
                />
              }
              {
                <Select
                  {...ui.props({
                    modelValue: $.emailSent,
                    options: $.emailSentOptions,
                    className: 'views-admin-ops-components-ops-alert-events-card__field-3',
                    onChange: ($event: any) => {
                      $.emailSent = String($event || '')
                    },
                  })}
                />
              }
              {columnSettings.picker()}
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    className: 'views-admin-ops-components-ops-alert-events-card__action',
                    disabled: $.loading,
                    onClick: $.loadFirstPage,
                  })}
                >
                  {
                    <svg
                      {...ui.dom({
                        className: [
                          'views-admin-ops-components-ops-alert-events-card__icon',
                          {
                            'views-admin-ops-components-ops-alert-events-card__icon-5': $.loading,
                          },
                        ],
                        fill: 'none',
                        viewBox: '0 0 24 24',
                        stroke: 'currentColor',
                      })}
                    >
                      {
                        <path
                          {...ui.dom({
                            strokeLinecap: 'round',
                            strokeLinejoin: 'round',
                            strokeWidth: '2',
                            d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                          })}
                        />
                      }
                    </svg>
                  }{' '}
                  {ui.text($.t('common.refresh'))}
                </LiquidButton>
              }
            </div>
          }
        </div>
      }
      <div className="min-w-0">
        <div className="max-h-96 overflow-y-auto" onScrollCapture={onScroll}>
          <DataTable className="md:max-h-96" columns={$.columns} data={$.events}
            loading={$.loading} rowKey="id" clickableRows stickyFirstColumn={false}
            expandableActions={false} resizableColumns={false} onRowClick={$.openDetail}
            slots={{
              'cell-fired_at': ({ row }: { row: AlertEvent }) => formatDateTime(row.fired_at || row.created_at),
              'cell-severity': ({ row }: { row: AlertEvent }) => (
                <div className="flex flex-wrap gap-1">
                  <LiquidBadge size="sm" variant={/^(p0|critical)$/i.test(row.severity) ? 'destructive'
                    : /^(p1|warning)$/i.test(row.severity) ? 'warning' : 'secondary'}>{row.severity || '-'}</LiquidBadge>
                  <LiquidBadge size="sm" variant={row.status === 'firing' ? 'destructive' : 'secondary'}>
                    {formatStatusLabel(row.status)}
                  </LiquidBadge>
                </div>
              ),
              'cell-platform': ({ row }: { row: AlertEvent }) => getDimensionString(row, 'platform') || '-',
              'cell-rule_id': ({ row }: { row: AlertEvent }) => '#' + row.rule_id,
              'cell-title': ({ row }: { row: AlertEvent }) => (
                <div className="max-w-72 text-start">
                  <LiquidButton type="button" variant="link" className="h-auto max-w-full p-0 font-semibold"
                    onClick={event => { event.stopPropagation(); void openDetail(row) }}>
                    <span className="truncate">{row.title || '-'}</span>
                  </LiquidButton>
                  {row.description && <div className="truncate text-xs text-muted-foreground" title={row.description}>{row.description}</div>}
                </div>
              ),
              'cell-duration': ({ row }: { row: AlertEvent }) => formatDurationLabel(row),
              'cell-dimensions': ({ row }: { row: AlertEvent }) => formatDimensionsSummary(row),
              'cell-email': ({ row }: { row: AlertEvent }) => (
                <span className="inline-flex items-center gap-1">
                  <Icon name={row.email_sent ? 'checkCircle' : 'ban'} size="sm" />
                  {t(row.email_sent ? 'admin.ops.alertEvents.table.emailSent' : 'admin.ops.alertEvents.table.emailIgnored')}
                </span>
              ),
              empty: () => t('admin.ops.alertEvents.empty'),
            }} />
        </div>
        {!$.loading && $.hasMore && $.events.length > 0 && (
          <LiquidButton variant="ghost" size="sm" className="mt-2 w-full" onClick={loadMore}
            loading={$.loadingMore} loadingText={t('admin.ops.alertEvents.loading')}>
            {t('common.more')}
          </LiquidButton>
        )}
      </div>
      {
        <BaseDialog
          {...ui.props({
            show: $.showDetail,
            title: $.t('admin.ops.alertEvents.detail.title'),
            width: 'wide',
            closeOnClickOutside: true,
            onClose: $.closeDetail,
          })}
        >
          {$.detailLoading ? (
            <div className="views-admin-ops-components-ops-alert-events-card__panel-19">
              {ui.text($.t('admin.ops.alertEvents.detail.loading'))}
            </div>
          ) : !$.selected ? (
            <div className="views-admin-ops-components-ops-alert-events-card__panel-20">
              {ui.text($.t('admin.ops.alertEvents.detail.empty'))}
            </div>
          ) : (
            <div className="views-admin-ops-components-ops-alert-events-card__panel-21">
              {
                <div className="views-admin-ops-components-ops-alert-events-card__panel-22">
                  {
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-23">
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-alert-events-card__panel-3">
                              {
                                <span
                                  {...ui.dom({
                                    className: [
                                      'views-admin-ops-components-ops-alert-events-card__text-8',
                                      $.severityBadgeClass(String($.selected.severity || '')),
                                    ],
                                  })}
                                >
                                  {ui.text($.selected.severity || '-')}
                                </span>
                              }
                              {
                                <span
                                  {...ui.dom({
                                    className: [
                                      'views-admin-ops-components-ops-alert-events-card__text-2',
                                      $.statusBadgeClass($.selected.status),
                                    ],
                                  })}
                                >
                                  {ui.text($.formatStatusLabel($.selected.status))}
                                </span>
                              }
                            </div>
                          }
                          {
                            <div className="views-admin-ops-components-ops-alert-events-card__panel-24">
                              {ui.text($.selected.title || '-')}
                            </div>
                          }
                          {$.selected.description ? (
                            <div className="views-admin-ops-components-ops-alert-events-card__panel-25">
                              {ui.text($.selected.description)}
                            </div>
                          ) : null}
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-26">
                          {
                            <div className="views-admin-ops-components-ops-alert-events-card__panel-27">
                              {
                                <span className="views-admin-ops-components-ops-alert-events-card__text-7">
                                  {ui.text($.t('admin.ops.alertEvents.detail.silence'))}
                                </span>
                              }
                              {
                                <Select
                                  {...ui.props({
                                    modelValue: $.silenceDuration,
                                    options: $.silenceDurationOptions,
                                    className: 'views-admin-ops-components-ops-alert-events-card__field-3',
                                    onChange: ($event: any) => {
                                      $.silenceDuration = String($event || '1h')
                                    },
                                  })}
                                />
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'outline',
                                    size: 'sm',
                                    type: 'button',
                                    className: '',
                                    disabled: $.detailActionLoading,
                                    onClick: $.silenceAlert,
                                  })}
                                >
                                  {<Icon {...ui.props({ name: 'ban', size: 'sm' })} />}{' '}
                                  {ui.text($.t('common.apply'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                size: 'sm',
                                type: 'button',
                                className: '',
                                disabled: $.detailActionLoading,
                                onClick: $.manualResolve,
                              })}
                            >
                              {<Icon {...ui.props({ name: 'checkCircle', size: 'sm' })} />}{' '}
                              {ui.text($.t('admin.ops.alertEvents.detail.manualResolve'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-alert-events-card__panel-28">
                  {
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-22">
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-29">
                          {ui.text($.t('admin.ops.alertEvents.detail.firedAt'))}
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-30">
                          {ui.text($.formatDateTime($.selected.fired_at || $.selected.created_at))}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-22">
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-29">
                          {ui.text($.t('admin.ops.alertEvents.detail.resolvedAt'))}
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-30">
                          {ui.text($.selected.resolved_at ? $.formatDateTime($.selected.resolved_at) : '-')}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-22">
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-29">
                          {ui.text($.t('admin.ops.alertEvents.detail.ruleId'))}
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-31">
                          {
                            <div className="views-admin-ops-components-ops-alert-events-card__panel-32">
                              {'#'}
                              {ui.text($.selected.rule_id)}
                            </div>
                          }
                          {
                            <a
                              {...ui.dom({
                                className: 'views-admin-ops-components-ops-alert-events-card__link',
                                href: `${gatewayPaths.traffic}?tab=alerts&open_alert_rules=1&alert_rule_id=${encodeURIComponent($.selected.rule_id)}`,
                              })}
                            >
                              {<Icon {...ui.props({ name: 'externalLink', size: 'xs' })} />}{' '}
                              {ui.text($.t('admin.ops.alertEvents.detail.viewRule'))}
                            </a>
                          }
                          {
                            <a
                              {...ui.dom({
                                className: 'views-admin-ops-components-ops-alert-events-card__link',
                                href: `${gatewayPaths.traffic}?tab=analysis&platform=${encodeURIComponent($.getDimensionString($.selected, 'platform') || '')}&group_id=${encodeURIComponent(String($.selected.dimensions?.group_id || ''))}&error_type=request&open_error_details=1`,
                              })}
                            >
                              {<Icon {...ui.props({ name: 'externalLink', size: 'xs' })} />}{' '}
                              {ui.text($.t('admin.ops.alertEvents.detail.viewLogs'))}
                            </a>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-22">
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-29">
                          {ui.text($.t('admin.ops.alertEvents.detail.dimensions'))}
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-alert-events-card__panel-33">
                          {$.getDimensionString($.selected, 'platform') ? (
                            <div>
                              {'platform='}
                              {ui.text($.getDimensionString($.selected, 'platform'))}
                            </div>
                          ) : null}
                          {$.selected.dimensions?.group_id ? (
                            <div>
                              {'group_id='}
                              {ui.text($.selected.dimensions.group_id)}
                            </div>
                          ) : null}
                          {$.getDimensionString($.selected, 'region') ? (
                            <div>
                              {'region='}
                              {ui.text($.getDimensionString($.selected, 'region'))}
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-alert-events-card__panel-34">
                  {
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-35">
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-alert-events-card__heading">
                              {ui.text($.t('admin.ops.alertEvents.detail.historyTitle'))}
                            </div>
                          }
                          {
                            <div className="views-admin-ops-components-ops-alert-events-card__panel-36">
                              {ui.text($.t('admin.ops.alertEvents.detail.historyHint'))}
                            </div>
                          }
                        </div>
                      }
                      {
                        <Select
                          {...ui.props({
                            modelValue: $.historyRange,
                            options: $.historyRangeOptions,
                            className: 'views-admin-ops-components-ops-alert-events-card__field-4',
                            onChange: ($event: any) => {
                              $.historyRange = String($event || '7d')
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {$.historyLoading ? (
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-37">
                      {ui.text($.t('admin.ops.alertEvents.detail.historyLoading'))}
                    </div>
                  ) : $.history.length === 0 ? (
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-37">
                      {ui.text($.t('admin.ops.alertEvents.detail.historyEmpty'))}
                    </div>
                  ) : (
                    <div className="views-admin-ops-components-ops-alert-events-card__panel-38">
                      {
                        <table className="views-admin-ops-components-ops-alert-events-card__table-2">
                          {
                            <thead className="views-admin-ops-components-ops-alert-events-card__header-2">
                              {
                                <tr>
                                  {
                                    <th className="views-admin-ops-components-ops-alert-events-card__heading-4">
                                      {ui.text($.t('admin.ops.alertEvents.table.time'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-ops-components-ops-alert-events-card__heading-4">
                                      {ui.text($.t('admin.ops.alertEvents.table.status'))}
                                    </th>
                                  }
                                  {
                                    <th className="views-admin-ops-components-ops-alert-events-card__heading-4">
                                      {ui.text($.t('admin.ops.alertEvents.table.metric'))}
                                    </th>
                                  }
                                </tr>
                              }
                            </thead>
                          }
                          {
                            <tbody className="views-admin-ops-components-ops-alert-events-card__body-2">
                              {ui.list($.history, (it) => (
                                <tr
                                  key={it.id}
                                  className="views-admin-ops-components-ops-alert-events-card__row-2"
                                >
                                  {
                                    <td className="views-admin-ops-components-ops-alert-events-card__cell-6">
                                      {ui.text($.formatDateTime(it.fired_at || it.created_at))}
                                    </td>
                                  }
                                  {
                                    <td className="views-admin-ops-components-ops-alert-events-card__cell-7">
                                      {
                                        <span
                                          {...ui.dom({
                                            className: [
                                              'views-admin-ops-components-ops-alert-events-card__text-2',
                                              $.statusBadgeClass(it.status),
                                            ],
                                          })}
                                        >
                                          {ui.text($.formatStatusLabel(it.status))}
                                        </span>
                                      }
                                    </td>
                                  }
                                  {
                                    <td className="views-admin-ops-components-ops-alert-events-card__cell-6">
                                      {typeof it.metric_value === 'number' &&
                                      typeof it.threshold_value === 'number' ? (
                                        <span>
                                          {ui.text(it.metric_value.toFixed(2))}
                                          {' / '}
                                          {ui.text(it.threshold_value.toFixed(2))}
                                        </span>
                                      ) : (
                                        <span>{'-'}</span>
                                      )}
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
            </div>
          )}
        </BaseDialog>
      }
    </div>
  )
})
