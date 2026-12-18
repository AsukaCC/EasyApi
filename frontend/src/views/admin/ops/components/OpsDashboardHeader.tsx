import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { formatDateWithOptions, formatDateValue } from '@/utils/datetime'
import { computed, onMounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import Select from '@/components/common/Select'
import HelpTooltip from '@/components/common/HelpTooltip'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import { adminAPI } from '@/api'
import {
  opsAPI,
  type OpsDashboardOverview,
  type OpsMetricThresholds,
  type OpsRealtimeTrafficSummary,
} from '@/api/admin/ops'
import type { OpsRequestDetailsPreset } from './OpsRequestDetailsModal'
import { useAdminSettingsStore } from '@/stores'
import { formatNumber } from '@/utils/format'
import { formatMemorySizeMB } from '../utils/opsFormatters'
import { accountPlatformOptions } from '@/utils/accountPlatforms'
import './OpsDashboardHeader.css'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsDashboardHeader',
  [
    'compact',
    'platform',
    'groupId',
    'timeRange',
    'queryMode',
    'loading',
    'lastUpdated',
    'thresholds',
    'autoRefreshEnabled',
    'autoRefreshCountdown',
    'fullscreen',
    'customStartTime',
    'customEndTime',
  ],
  [
    'onUpdatePlatform',
    'onUpdateGroup',
    'onUpdateTimeRange',
    'onUpdateQueryMode',
    'onUpdateCustomTimeRange',
    'onRefresh',
    'onOpenRequestDetails',
    'onOpenErrorDetails',
    'onOpenSettings',
    'onOpenAlertRules',
    'onEnterFullscreen',
    'onExitFullscreen',
  ],
  ['compact', 'loading', 'autoRefreshEnabled', 'fullscreen'],
  (ctx) => {
    type RealtimeWindow = '1min' | '5min' | '30min' | '1h'

    interface Props {
      overview?: OpsDashboardOverview | null
      compact?: boolean
      platform: string
      groupId: string | null
      timeRange: string
      queryMode: string
      loading: boolean
      lastUpdated: Date | null
      thresholds?: OpsMetricThresholds | null // 阈值配置
      autoRefreshEnabled?: boolean
      autoRefreshCountdown?: number
      fullscreen?: boolean
      customStartTime?: string | null
      customEndTime?: string | null
    }

    interface Emits {
      (e: 'update:platform', value: string): void
      (e: 'update:group', value: string | null): void
      (e: 'update:timeRange', value: string): void
      (e: 'update:queryMode', value: string): void
      (e: 'update:customTimeRange', startTime: string, endTime: string): void
      (e: 'refresh'): void
      (e: 'openRequestDetails', preset?: OpsRequestDetailsPreset): void
      (e: 'openErrorDetails', kind: 'request' | 'upstream'): void
      (e: 'openSettings'): void
      (e: 'openAlertRules'): void
      (e: 'enterFullscreen'): void
      (e: 'exitFullscreen'): void
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<Emits>()

    const { t } = useI18n()
    const adminSettingsStore = useAdminSettingsStore()

    const realtimeWindow = ref<RealtimeWindow>('1min')

    const overview = computed(() => props.overview ?? null)
    const systemMetrics = computed(() => overview.value?.system_metrics ?? null)

    const REALTIME_WINDOW_MINUTES: Record<RealtimeWindow, number> = {
      '1min': 1,
      '5min': 5,
      '30min': 30,
      '1h': 60,
    }

    const TOOLBAR_RANGE_MINUTES: Record<string, number> = {
      '5m': 5,
      '30m': 30,
      '1h': 60,
      '6h': 6 * 60,
      '24h': 24 * 60,
    }

    const availableRealtimeWindows = computed(() => {
      const toolbarMinutes = TOOLBAR_RANGE_MINUTES[props.timeRange] ?? 60
      return (['1min', '5min', '30min', '1h'] as const).filter(
        (w) => REALTIME_WINDOW_MINUTES[w] <= toolbarMinutes,
      )
    })

    watch(
      () => props.timeRange,
      () => {
        // The realtime window must be inside the toolbar window; reset to keep UX predictable.
        realtimeWindow.value = '1min'
        // Keep realtime traffic consistent with toolbar changes even when the window is already 1min.
        loadRealtimeTrafficSummary()
      },
    )

    // --- Filters ---

    const showCustomTimeRangeDialog = ref(false)
    const customStartTimeInput = ref('')
    const customEndTimeInput = ref('')

    function formatCustomTimeRangeLabel(startTime: string, endTime: string): string {
      return `${formatDateValue(startTime, 'MM-DD HH:mm')} ~ ${formatDateValue(endTime, 'MM-DD HH:mm')}`
    }

    const groups = ref<Array<{ id: string; name: string; platform: string }>>([])

    const platformOptions = computed(() => [
      { value: '', label: t('common.all') },
      ...accountPlatformOptions(t),
    ])

    const timeRangeOptions = computed(() => [
      { value: '5m', label: t('admin.ops.timeRange.5m') },
      { value: '30m', label: t('admin.ops.timeRange.30m') },
      { value: '1h', label: t('admin.ops.timeRange.1h') },
      { value: '6h', label: t('admin.ops.timeRange.6h') },
      { value: '24h', label: t('admin.ops.timeRange.24h') },
      {
        value: 'custom',
        label:
          props.timeRange === 'custom' && props.customStartTime && props.customEndTime
            ? `${t('admin.ops.timeRange.custom')} (${formatCustomTimeRangeLabel(props.customStartTime, props.customEndTime)})`
            : t('admin.ops.timeRange.custom'),
      },
    ])

    const queryModeOptions = computed(() => [
      { value: 'auto', label: t('admin.ops.queryMode.auto') },
      { value: 'raw', label: t('admin.ops.queryMode.raw') },
      { value: 'preagg', label: t('admin.ops.queryMode.preagg') },
    ])

    const groupOptions = computed(() => {
      const filtered = props.platform
        ? groups.value.filter((g) => g.platform === props.platform)
        : groups.value
      return [
        { value: null, label: t('common.all') },
        ...filtered.map((g) => ({ value: g.id, label: g.name })),
      ]
    })

    watch(
      () => props.platform,
      (newPlatform) => {
        if (!newPlatform) return
        const currentGroup = groups.value.find((g) => g.id === props.groupId)
        if (currentGroup && currentGroup.platform !== newPlatform) {
          emit('update:group', null)
        }
      },
    )

    onMounted(async () => {
      try {
        const list = await adminAPI.groups.getAll()
        groups.value = list.map((g) => ({ id: g.id, name: g.name, platform: g.platform }))
      } catch (e) {
        console.error('[OpsDashboardHeader] Failed to load groups', e)
        groups.value = []
      }
    })

    function handlePlatformChange(val: string | number | boolean | null) {
      emit('update:platform', String(val || ''))
    }

    function handleGroupChange(val: string | number | boolean | null) {
      if (val === null || val === '' || typeof val === 'boolean') {
        emit('update:group', null)
        return
      }
      const id = String(val).trim()
      emit('update:group', id || null)
    }

    function handleTimeRangeChange(val: string | number | boolean | null) {
      const newValue = String(val || '1h')
      if (newValue === 'custom') {
        // 初始化为最近1小时
        const now = new Date()
        const oneHourAgo = new Date(now.getTime() - 60 * 60 * 1000)
        customStartTimeInput.value = formatDateValue(oneHourAgo, 'YYYY-MM-DDTHH:mm')
        customEndTimeInput.value = formatDateValue(now, 'YYYY-MM-DDTHH:mm')
        showCustomTimeRangeDialog.value = true
      } else {
        emit('update:timeRange', newValue)
      }
    }

    function handleCustomTimeRangeConfirm() {
      if (!customStartTimeInput.value || !customEndTimeInput.value) return
      const startTime = new Date(customStartTimeInput.value).toISOString()
      const endTime = new Date(customEndTimeInput.value).toISOString()
      // Emit custom time range first so the parent can build correct API params
      // when it reacts to timeRange switching to "custom".
      emit('update:customTimeRange', startTime, endTime)
      emit('update:timeRange', 'custom')
      showCustomTimeRangeDialog.value = false
    }

    function handleCustomTimeRangeCancel() {
      showCustomTimeRangeDialog.value = false
      // 如果当前不是 custom，不需要做任何事
      // 如果当前是 custom，保持不变
    }

    function handleQueryModeChange(val: string | number | boolean | null) {
      emit('update:queryMode', String(val || 'auto'))
    }

    function openDetails(preset?: OpsRequestDetailsPreset) {
      emit('openRequestDetails', preset)
    }

    function openErrorDetails(kind: 'request' | 'upstream') {
      emit('openErrorDetails', kind)
    }

    // --- Threshold checking helpers ---
    type ThresholdLevel = 'normal' | 'warning' | 'critical'

    function getSLAThresholdLevel(slaPercent: number | null): ThresholdLevel {
      if (slaPercent == null) return 'normal'
      const threshold = props.thresholds?.sla_percent_min
      if (threshold == null) return 'normal'

      // SLA is "higher is better":
      // - below threshold => critical
      // - within +0.1% buffer => warning
      const warningBuffer = 0.1

      if (slaPercent < threshold) return 'critical'
      if (slaPercent < threshold + warningBuffer) return 'warning'
      return 'normal'
    }

    function getTTFTThresholdLevel(ttftMs: number | null): ThresholdLevel {
      if (ttftMs == null) return 'normal'
      const threshold = props.thresholds?.ttft_p99_ms_max
      if (threshold == null) return 'normal'
      if (ttftMs >= threshold) return 'critical'
      if (ttftMs >= threshold * 0.8) return 'warning'
      return 'normal'
    }

    function getRequestErrorRateThresholdLevel(errorRatePercent: number | null): ThresholdLevel {
      if (errorRatePercent == null) return 'normal'
      const threshold = props.thresholds?.request_error_rate_percent_max
      if (threshold == null) return 'normal'
      if (errorRatePercent >= threshold) return 'critical'
      if (errorRatePercent >= threshold * 0.8) return 'warning'
      return 'normal'
    }

    function getUpstreamErrorRateThresholdLevel(upstreamErrorRatePercent: number | null): ThresholdLevel {
      if (upstreamErrorRatePercent == null) return 'normal'
      const threshold = props.thresholds?.upstream_error_rate_percent_max
      if (threshold == null) return 'normal'
      if (upstreamErrorRatePercent >= threshold) return 'critical'
      if (upstreamErrorRatePercent >= threshold * 0.8) return 'warning'
      return 'normal'
    }

    function getThresholdColorClass(level: ThresholdLevel): string {
      switch (level) {
        case 'critical':
          return 'views-admin-ops-components-ops-dashboard-header__state'
        case 'warning':
          return 'views-admin-ops-components-ops-dashboard-header__state-2'
        default:
          return 'views-admin-ops-components-ops-dashboard-header__state-3'
      }
    }

    // --- Realtime / Overview labels ---

    const totalRequestsLabel = computed(() => formatNumber(overview.value?.request_count_total ?? 0))
    const totalTokensLabel = computed(() => formatNumber(overview.value?.token_consumed ?? 0))

    const realtimeTrafficSummary = ref<OpsRealtimeTrafficSummary | null>(null)
    const realtimeTrafficLoading = ref(false)

    function makeZeroRealtimeTrafficSummary(): OpsRealtimeTrafficSummary {
      const now = new Date().toISOString()
      return {
        window: realtimeWindow.value,
        start_time: now,
        end_time: now,
        platform: props.platform,
        group_id: props.groupId,
        qps: { current: 0, peak: 0, avg: 0 },
        tps: { current: 0, peak: 0, avg: 0 },
      }
    }

    async function loadRealtimeTrafficSummary() {
      if (realtimeTrafficLoading.value) return
      if (!adminSettingsStore.opsRealtimeMonitoringEnabled) {
        realtimeTrafficSummary.value = makeZeroRealtimeTrafficSummary()
        return
      }
      realtimeTrafficLoading.value = true
      try {
        const res = await opsAPI.getRealtimeTrafficSummary(
          realtimeWindow.value,
          props.platform,
          props.groupId,
        )
        if (res && res.enabled === false) {
          adminSettingsStore.setOpsRealtimeMonitoringEnabledLocal(false)
        }
        realtimeTrafficSummary.value = res?.summary ?? null
      } catch (err) {
        console.error('[OpsDashboardHeader] Failed to load realtime traffic summary', err)
        realtimeTrafficSummary.value = null
      } finally {
        realtimeTrafficLoading.value = false
      }
    }

    watch(
      () => [realtimeWindow.value, props.platform, props.groupId] as const,
      () => {
        loadRealtimeTrafficSummary()
      },
      { immediate: true },
    )

    watch(
      () => adminSettingsStore.opsRealtimeMonitoringEnabled,
      (enabled) => {
        if (!enabled) {
          // Keep UI stable when realtime monitoring is turned off.
          realtimeTrafficSummary.value = makeZeroRealtimeTrafficSummary()
        } else {
          loadRealtimeTrafficSummary()
        }
      },
      { immediate: true },
    )

    // Realtime traffic refresh follows the parent (OpsDashboard) refresh cadence.
    watch(
      () => [props.autoRefreshEnabled, props.autoRefreshCountdown, props.loading] as const,
      ([enabled, countdown, loading]) => {
        if (!enabled) return
        if (loading) return
        // Treat countdown reset (or reaching 0) as a refresh boundary.
        if (countdown === 0) {
          loadRealtimeTrafficSummary()
        }
      },
    )

    // no-op: parent controls refresh cadence

    const displayRealTimeQps = computed(() => {
      const v = realtimeTrafficSummary.value?.qps?.current
      return typeof v === 'number' && Number.isFinite(v) ? v : 0
    })

    const displayRealTimeTps = computed(() => {
      const v = realtimeTrafficSummary.value?.tps?.current
      return typeof v === 'number' && Number.isFinite(v) ? v : 0
    })

    const realtimeQpsPeakLabel = computed(() => {
      const v = realtimeTrafficSummary.value?.qps?.peak
      return typeof v === 'number' && Number.isFinite(v) ? v.toFixed(1) : '-'
    })
    const realtimeTpsPeakLabel = computed(() => {
      const v = realtimeTrafficSummary.value?.tps?.peak
      return typeof v === 'number' && Number.isFinite(v) ? v.toFixed(1) : '-'
    })
    const realtimeQpsAvgLabel = computed(() => {
      const v = realtimeTrafficSummary.value?.qps?.avg
      return typeof v === 'number' && Number.isFinite(v) ? v.toFixed(1) : '-'
    })
    const realtimeTpsAvgLabel = computed(() => {
      const v = realtimeTrafficSummary.value?.tps?.avg
      return typeof v === 'number' && Number.isFinite(v) ? v.toFixed(1) : '-'
    })

    const qpsAvgLabel = computed(() => {
      const v = overview.value?.qps?.avg
      if (typeof v !== 'number') return '-'
      return v.toFixed(1)
    })

    const tpsAvgLabel = computed(() => {
      const v = overview.value?.tps?.avg
      if (typeof v !== 'number') return '-'
      return v.toFixed(1)
    })

    const slaPercent = computed(() => {
      const v = overview.value?.sla
      if (typeof v !== 'number') return null
      if ((overview.value?.request_count_sla ?? 0) <= 0) return null
      return v * 100
    })

    const errorRatePercent = computed(() => {
      const v = overview.value?.error_rate
      if (typeof v !== 'number') return null
      return v * 100
    })

    const upstreamErrorRatePercent = computed(() => {
      const v = overview.value?.upstream_error_rate
      if (typeof v !== 'number') return null
      return v * 100
    })

    const durationP99Ms = computed(() => overview.value?.duration?.p99_ms ?? null)
    const durationP95Ms = computed(() => overview.value?.duration?.p95_ms ?? null)
    const durationP90Ms = computed(() => overview.value?.duration?.p90_ms ?? null)
    const durationP50Ms = computed(() => overview.value?.duration?.p50_ms ?? null)
    const durationAvgMs = computed(() => overview.value?.duration?.avg_ms ?? null)
    const durationMaxMs = computed(() => overview.value?.duration?.max_ms ?? null)

    const ttftP99Ms = computed(() => overview.value?.ttft?.p99_ms ?? null)
    const ttftP95Ms = computed(() => overview.value?.ttft?.p95_ms ?? null)
    const ttftP90Ms = computed(() => overview.value?.ttft?.p90_ms ?? null)
    const ttftP50Ms = computed(() => overview.value?.ttft?.p50_ms ?? null)
    const ttftAvgMs = computed(() => overview.value?.ttft?.avg_ms ?? null)
    const ttftMaxMs = computed(() => overview.value?.ttft?.max_ms ?? null)

    // --- Health Score & Diagnosis (primary) ---

    const isSystemIdle = computed(() => {
      const ov = overview.value
      if (!ov) return true
      const qps = ov.qps?.current
      const errorRate = ov.error_rate ?? 0
      return (qps ?? 0) === 0 && errorRate === 0
    })

    const healthScoreValue = computed<number | null>(() => {
      const v = overview.value?.health_score
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const healthScoreColor = computed(() => {
      if (isSystemIdle.value) return '#9ca3af' // gray-400
      const score = healthScoreValue.value
      if (score == null) return '#9ca3af'
      if (score >= 90) return '#10b981' // green
      if (score >= 60) return '#f59e0b' // yellow
      return '#ef4444' // red
    })

    const healthScoreClass = computed(() => {
      if (isSystemIdle.value) return 'status-text--neutral'
      const score = healthScoreValue.value
      if (score == null) return 'status-text--neutral'
      if (score >= 90) return 'status-text--success'
      if (score >= 60) return 'status-text--warning'
      return 'status-text--danger'
    })

    const circleSize = computed(() => (props.fullscreen ? 140 : 100))
    const strokeWidth = computed(() => (props.fullscreen ? 10 : 8))
    const radius = computed(() => (circleSize.value - strokeWidth.value) / 2)
    const circumference = computed(() => 2 * Math.PI * radius.value)
    const dashOffset = computed(() => {
      if (isSystemIdle.value) return 0
      if (healthScoreValue.value == null) return 0
      const score = Math.max(0, Math.min(100, healthScoreValue.value))
      return circumference.value - (score / 100) * circumference.value
    })

    interface DiagnosisItem {
      type: 'critical' | 'warning' | 'info'
      message: string
      impact: string
      action?: string
    }

    const diagnosisReport = computed<DiagnosisItem[]>(() => {
      const ov = overview.value
      if (!ov) return []

      const report: DiagnosisItem[] = []

      if (isSystemIdle.value) {
        report.push({
          type: 'info',
          message: t('admin.ops.diagnosis.idle'),
          impact: t('admin.ops.diagnosis.idleImpact'),
        })
        return report
      }

      // Resource diagnostics (highest priority)
      const sm = ov.system_metrics
      if (sm) {
        if (sm.db_ok === false) {
          report.push({
            type: 'critical',
            message: t('admin.ops.diagnosis.dbDown'),
            impact: t('admin.ops.diagnosis.dbDownImpact'),
            action: t('admin.ops.diagnosis.dbDownAction'),
          })
        }
        if (sm.redis_ok === false) {
          report.push({
            type: 'warning',
            message: t('admin.ops.diagnosis.redisDown'),
            impact: t('admin.ops.diagnosis.redisDownImpact'),
            action: t('admin.ops.diagnosis.redisDownAction'),
          })
        }

        const cpuPct = sm.cpu_usage_percent ?? 0
        if (cpuPct > 90) {
          report.push({
            type: 'critical',
            message: t('admin.ops.diagnosis.cpuCritical', { usage: cpuPct.toFixed(1) }),
            impact: t('admin.ops.diagnosis.cpuCriticalImpact'),
            action: t('admin.ops.diagnosis.cpuCriticalAction'),
          })
        } else if (cpuPct > 80) {
          report.push({
            type: 'warning',
            message: t('admin.ops.diagnosis.cpuHigh', { usage: cpuPct.toFixed(1) }),
            impact: t('admin.ops.diagnosis.cpuHighImpact'),
            action: t('admin.ops.diagnosis.cpuHighAction'),
          })
        }

        const memPct = sm.memory_usage_percent ?? 0
        if (memPct > 90) {
          report.push({
            type: 'critical',
            message: t('admin.ops.diagnosis.memoryCritical', { usage: memPct.toFixed(1) }),
            impact: t('admin.ops.diagnosis.memoryCriticalImpact'),
            action: t('admin.ops.diagnosis.memoryCriticalAction'),
          })
        } else if (memPct > 85) {
          report.push({
            type: 'warning',
            message: t('admin.ops.diagnosis.memoryHigh', { usage: memPct.toFixed(1) }),
            impact: t('admin.ops.diagnosis.memoryHighImpact'),
            action: t('admin.ops.diagnosis.memoryHighAction'),
          })
        }
      }

      const ttftP99 = ov.ttft?.p99_ms ?? 0
      if (ttftP99 > 500) {
        report.push({
          type: 'warning',
          message: t('admin.ops.diagnosis.ttftHigh', { ttft: ttftP99.toFixed(0) }),
          impact: t('admin.ops.diagnosis.ttftHighImpact'),
          action: t('admin.ops.diagnosis.ttftHighAction'),
        })
      }

      // Error rate diagnostics (adjusted thresholds)
      const upstreamRatePct = (ov.upstream_error_rate ?? 0) * 100
      if (upstreamRatePct > 5) {
        report.push({
          type: 'critical',
          message: t('admin.ops.diagnosis.upstreamCritical', { rate: upstreamRatePct.toFixed(2) }),
          impact: t('admin.ops.diagnosis.upstreamCriticalImpact'),
          action: t('admin.ops.diagnosis.upstreamCriticalAction'),
        })
      } else if (upstreamRatePct > 2) {
        report.push({
          type: 'warning',
          message: t('admin.ops.diagnosis.upstreamHigh', { rate: upstreamRatePct.toFixed(2) }),
          impact: t('admin.ops.diagnosis.upstreamHighImpact'),
          action: t('admin.ops.diagnosis.upstreamHighAction'),
        })
      }

      const errorPct = (ov.error_rate ?? 0) * 100
      if (errorPct > 3) {
        report.push({
          type: 'critical',
          message: t('admin.ops.diagnosis.errorHigh', { rate: errorPct.toFixed(2) }),
          impact: t('admin.ops.diagnosis.errorHighImpact'),
          action: t('admin.ops.diagnosis.errorHighAction'),
        })
      } else if (errorPct > 0.5) {
        report.push({
          type: 'warning',
          message: t('admin.ops.diagnosis.errorElevated', { rate: errorPct.toFixed(2) }),
          impact: t('admin.ops.diagnosis.errorElevatedImpact'),
          action: t('admin.ops.diagnosis.errorElevatedAction'),
        })
      }

      // SLA diagnostics
      const slaPct = (ov.sla ?? 0) * 100
      if (slaPct < 90) {
        report.push({
          type: 'critical',
          message: t('admin.ops.diagnosis.slaCritical', { sla: slaPct.toFixed(2) }),
          impact: t('admin.ops.diagnosis.slaCriticalImpact'),
          action: t('admin.ops.diagnosis.slaCriticalAction'),
        })
      } else if (slaPct < 98) {
        report.push({
          type: 'warning',
          message: t('admin.ops.diagnosis.slaLow', { sla: slaPct.toFixed(2) }),
          impact: t('admin.ops.diagnosis.slaLowImpact'),
          action: t('admin.ops.diagnosis.slaLowAction'),
        })
      }

      // Health score diagnostics (lowest priority)
      if (healthScoreValue.value != null) {
        if (healthScoreValue.value < 60) {
          report.push({
            type: 'critical',
            message: t('admin.ops.diagnosis.healthCritical', { score: healthScoreValue.value }),
            impact: t('admin.ops.diagnosis.healthCriticalImpact'),
            action: t('admin.ops.diagnosis.healthCriticalAction'),
          })
        } else if (healthScoreValue.value < 90) {
          report.push({
            type: 'warning',
            message: t('admin.ops.diagnosis.healthLow', { score: healthScoreValue.value }),
            impact: t('admin.ops.diagnosis.healthLowImpact'),
            action: t('admin.ops.diagnosis.healthLowAction'),
          })
        }
      }

      if (report.length === 0) {
        report.push({
          type: 'info',
          message: t('admin.ops.diagnosis.healthy'),
          impact: t('admin.ops.diagnosis.healthyImpact'),
        })
      }

      return report
    })

    // --- System health (secondary) ---

    function formatTimeShort(ts?: string | null): string {
      if (!ts) return '-'
      const d = new Date(ts)
      if (Number.isNaN(d.getTime())) return '-'
      return formatDateWithOptions(d, { hour: '2-digit', minute: '2-digit', second: '2-digit' }, undefined)
    }

    const cpuPercentValue = computed<number | null>(() => {
      const v = systemMetrics.value?.cpu_usage_percent
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const cpuPercentClass = computed(() => {
      const v = cpuPercentValue.value
      if (v == null) return 'views-admin-ops-components-ops-dashboard-header__state-4'
      if (v >= 95) return 'views-admin-ops-components-ops-dashboard-header__state-5'
      if (v >= 80) return 'views-admin-ops-components-ops-dashboard-header__state-2'
      return 'views-admin-ops-components-ops-dashboard-header__state-6'
    })

    const memPercentValue = computed<number | null>(() => {
      const v = systemMetrics.value?.memory_usage_percent
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const memPercentClass = computed(() => {
      const v = memPercentValue.value
      if (v == null) return 'views-admin-ops-components-ops-dashboard-header__state-4'
      if (v >= 95) return 'views-admin-ops-components-ops-dashboard-header__state-5'
      if (v >= 85) return 'views-admin-ops-components-ops-dashboard-header__state-2'
      return 'views-admin-ops-components-ops-dashboard-header__state-6'
    })

    const dbConnActiveValue = computed<number | null>(() => {
      const v = systemMetrics.value?.db_conn_active
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const dbConnIdleValue = computed<number | null>(() => {
      const v = systemMetrics.value?.db_conn_idle
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const dbConnWaitingValue = computed<number | null>(() => {
      const v = systemMetrics.value?.db_conn_waiting
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const dbConnOpenValue = computed<number | null>(() => {
      if (dbConnActiveValue.value == null || dbConnIdleValue.value == null) return null
      return dbConnActiveValue.value + dbConnIdleValue.value
    })

    const dbMaxOpenConnsValue = computed<number | null>(() => {
      const v = systemMetrics.value?.db_max_open_conns
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const dbUsagePercent = computed<number | null>(() => {
      if (
        dbConnOpenValue.value == null ||
        dbMaxOpenConnsValue.value == null ||
        dbMaxOpenConnsValue.value <= 0
      )
        return null
      return Math.min(100, Math.max(0, (dbConnOpenValue.value / dbMaxOpenConnsValue.value) * 100))
    })

    const dbMiddleLabel = computed(() => {
      if (systemMetrics.value?.db_ok === false) return 'FAIL'
      if (dbUsagePercent.value != null) return `${dbUsagePercent.value.toFixed(0)}%`
      if (systemMetrics.value?.db_ok === true) return t('admin.ops.ok')
      return t('admin.ops.noData')
    })

    const dbMiddleClass = computed(() => {
      if (systemMetrics.value?.db_ok === false)
        return 'views-admin-ops-components-ops-dashboard-header__state-5'
      if (dbUsagePercent.value != null) {
        if (dbUsagePercent.value >= 90) return 'views-admin-ops-components-ops-dashboard-header__state-5'
        if (dbUsagePercent.value >= 70) return 'views-admin-ops-components-ops-dashboard-header__state-2'
        return 'views-admin-ops-components-ops-dashboard-header__state-6'
      }
      if (systemMetrics.value?.db_ok === true)
        return 'views-admin-ops-components-ops-dashboard-header__state-6'
      return 'views-admin-ops-components-ops-dashboard-header__state-4'
    })

    const redisConnTotalValue = computed<number | null>(() => {
      const v = systemMetrics.value?.redis_conn_total
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const redisConnIdleValue = computed<number | null>(() => {
      const v = systemMetrics.value?.redis_conn_idle
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const redisConnActiveValue = computed<number | null>(() => {
      if (redisConnTotalValue.value == null || redisConnIdleValue.value == null) return null
      return Math.max(redisConnTotalValue.value - redisConnIdleValue.value, 0)
    })

    const redisPoolSizeValue = computed<number | null>(() => {
      const v = systemMetrics.value?.redis_pool_size
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const redisUsagePercent = computed<number | null>(() => {
      if (
        redisConnTotalValue.value == null ||
        redisPoolSizeValue.value == null ||
        redisPoolSizeValue.value <= 0
      )
        return null
      return Math.min(100, Math.max(0, (redisConnTotalValue.value / redisPoolSizeValue.value) * 100))
    })

    const redisMiddleLabel = computed(() => {
      if (systemMetrics.value?.redis_ok === false) return 'FAIL'
      if (redisUsagePercent.value != null) return `${redisUsagePercent.value.toFixed(0)}%`
      if (systemMetrics.value?.redis_ok === true) return t('admin.ops.ok')
      return t('admin.ops.noData')
    })

    const redisMiddleClass = computed(() => {
      if (systemMetrics.value?.redis_ok === false)
        return 'views-admin-ops-components-ops-dashboard-header__state-5'
      if (redisUsagePercent.value != null) {
        if (redisUsagePercent.value >= 90) return 'views-admin-ops-components-ops-dashboard-header__state-5'
        if (redisUsagePercent.value >= 70) return 'views-admin-ops-components-ops-dashboard-header__state-2'
        return 'views-admin-ops-components-ops-dashboard-header__state-6'
      }
      if (systemMetrics.value?.redis_ok === true)
        return 'views-admin-ops-components-ops-dashboard-header__state-6'
      return 'views-admin-ops-components-ops-dashboard-header__state-4'
    })

    const goroutineCountValue = computed<number | null>(() => {
      const v = systemMetrics.value?.goroutine_count
      return typeof v === 'number' && Number.isFinite(v) ? v : null
    })

    const goroutinesWarnThreshold = 8_000
    const goroutinesCriticalThreshold = 15_000

    const goroutineStatus = computed<'ok' | 'warning' | 'critical' | 'unknown'>(() => {
      const n = goroutineCountValue.value
      if (n == null) return 'unknown'
      if (n >= goroutinesCriticalThreshold) return 'critical'
      if (n >= goroutinesWarnThreshold) return 'warning'
      return 'ok'
    })

    const goroutineStatusLabel = computed(() => {
      switch (goroutineStatus.value) {
        case 'ok':
          return t('admin.ops.ok')
        case 'warning':
          return t('common.warning')
        case 'critical':
          return t('common.critical')
        default:
          return t('admin.ops.noData')
      }
    })

    const goroutineStatusClass = computed(() => {
      switch (goroutineStatus.value) {
        case 'ok':
          return 'views-admin-ops-components-ops-dashboard-header__state-6'
        case 'warning':
          return 'views-admin-ops-components-ops-dashboard-header__state-2'
        case 'critical':
          return 'views-admin-ops-components-ops-dashboard-header__state-5'
        default:
          return 'views-admin-ops-components-ops-dashboard-header__state-4'
      }
    })

    const jobHeartbeats = computed(() => overview.value?.job_heartbeats ?? [])

    const jobsStatus = computed<'ok' | 'warn' | 'unknown'>(() => {
      const list = jobHeartbeats.value
      if (!list.length) return 'unknown'
      for (const hb of list) {
        if (!hb) continue
        if (hb.last_error_at && (!hb.last_success_at || hb.last_error_at > hb.last_success_at)) return 'warn'
      }
      return 'ok'
    })

    const jobsWarnCount = computed(() => {
      let warn = 0
      for (const hb of jobHeartbeats.value) {
        if (!hb) continue
        if (hb.last_error_at && (!hb.last_success_at || hb.last_error_at > hb.last_success_at)) warn++
      }
      return warn
    })

    const jobsStatusLabel = computed(() => {
      switch (jobsStatus.value) {
        case 'ok':
          return t('admin.ops.ok')
        case 'warn':
          return t('common.warning')
        default:
          return t('admin.ops.noData')
      }
    })

    const jobsStatusClass = computed(() => {
      switch (jobsStatus.value) {
        case 'ok':
          return 'views-admin-ops-components-ops-dashboard-header__state-6'
        case 'warn':
          return 'views-admin-ops-components-ops-dashboard-header__state-2'
        default:
          return 'views-admin-ops-components-ops-dashboard-header__state-4'
      }
    })

    const showJobsDetails = ref(false)
    const metricsExpanded = ref(false)

    function openJobsDetails() {
      showJobsDetails.value = true
    }

    function handleToolbarRefresh() {
      loadRealtimeTrafficSummary()
      emit('refresh')
    }

    const $ = ui.bindings({
      props,
      t,
      formatDateValue,
      platformOptions,
      handlePlatformChange,
      groupOptions,
      handleGroupChange,
      timeRangeOptions,
      handleTimeRangeChange,
      queryModeOptions,
      handleQueryModeChange,
      handleToolbarRefresh,
      emit,
      healthScoreClass,
      isSystemIdle,
      healthScoreValue,
      totalRequestsLabel,
      slaPercent,
      errorRatePercent,
      metricsExpanded,
      overview,
      diagnosisReport,
      circleSize,
      radius,
      strokeWidth,
      healthScoreColor,
      circumference,
      dashOffset,
      availableRealtimeWindows,
      realtimeWindow,
      displayRealTimeQps,
      displayRealTimeTps,
      realtimeQpsPeakLabel,
      realtimeTpsPeakLabel,
      realtimeQpsAvgLabel,
      realtimeTpsAvgLabel,
      openDetails,
      totalTokensLabel,
      qpsAvgLabel,
      tpsAvgLabel,
      getSLAThresholdLevel,
      getThresholdColorClass,
      formatNumber,
      durationP99Ms,
      durationP95Ms,
      durationP90Ms,
      durationP50Ms,
      durationAvgMs,
      durationMaxMs,
      getTTFTThresholdLevel,
      ttftP99Ms,
      ttftP95Ms,
      ttftP90Ms,
      ttftP50Ms,
      ttftAvgMs,
      ttftMaxMs,
      openErrorDetails,
      getRequestErrorRateThresholdLevel,
      getUpstreamErrorRateThresholdLevel,
      upstreamErrorRatePercent,
      cpuPercentClass,
      cpuPercentValue,
      memPercentClass,
      memPercentValue,
      systemMetrics,
      formatMemorySizeMB,
      dbMiddleClass,
      dbMiddleLabel,
      dbConnOpenValue,
      dbMaxOpenConnsValue,
      dbConnActiveValue,
      dbConnIdleValue,
      dbConnWaitingValue,
      redisMiddleClass,
      redisMiddleLabel,
      redisConnTotalValue,
      redisPoolSizeValue,
      redisConnActiveValue,
      redisConnIdleValue,
      goroutineStatusClass,
      goroutineStatusLabel,
      goroutineCountValue,
      goroutinesWarnThreshold,
      goroutinesCriticalThreshold,
      openJobsDetails,
      jobsStatusClass,
      jobsStatusLabel,
      jobHeartbeats,
      jobsWarnCount,
      showJobsDetails,
      formatTimeShort,
      showCustomTimeRangeDialog,
      handleCustomTimeRangeCancel,
      customStartTimeInput,
      customEndTimeInput,
      handleCustomTimeRangeConfirm,
    })
    return () => (
      <div
        {...ui.dom({
          'data-s-708bb6608': '',
          className: [
            'views-admin-ops-components-ops-dashboard-header__panel-64',
            $.props.fullscreen
              ? 'views-admin-ops-components-ops-dashboard-header__panel-65'
              : 'views-admin-ops-components-ops-dashboard-header__panel-66 card-body',
          ],
        })}
      >
        {
          <div data-s-708bb6608="" className="views-admin-ops-components-ops-dashboard-header__panel">
            {
              <div data-s-708bb6608="">
                {$.props.fullscreen ? (
                  <h1
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__heading"
                  >
                    {
                      <svg
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__icon"
                        fill="none"
                        viewBox="0 0 24 24"
                        stroke="currentColor"
                      >
                        {
                          <path
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M9 19v-6a2 2 0 00-2-2H5a2 2 0 00-2 2v6a2 2 0 002 2h2a2 2 0 002-2zm0 0V9a2 2 0 012-2h2a2 2 0 012 2v10m-6 0a2 2 0 002 2h2a2 2 0 002-2m0 0V5a2 2 0 012-2h2a2 2 0 01-2 2h-2a2 2 0 01-2-2z',
                            })}
                          />
                        }
                      </svg>
                    }{' '}
                    {ui.text($.t('admin.ops.title'))}
                  </h1>
                ) : null}
                {!$.props.fullscreen ? (
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-2"
                  >
                    {
                      <span
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: 'views-admin-ops-components-ops-dashboard-header__text',
                          title: $.props.loading ? $.t('admin.ops.loadingText') : $.t('admin.ops.ready'),
                        })}
                      >
                        {
                          <span
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__text-2"
                          >
                            {
                              <span
                                {...ui.dom({
                                  'data-s-708bb6608': '',
                                  className: [
                                    'views-admin-ops-components-ops-dashboard-header__text-3',
                                    $.props.loading
                                      ? 'views-admin-ops-components-ops-dashboard-header__text-17'
                                      : 'views-admin-ops-components-ops-dashboard-header__text-18',
                                  ],
                                })}
                              />
                            }
                          </span>
                        }{' '}
                        {ui.text($.props.loading ? $.t('admin.ops.loadingText') : $.t('admin.ops.ready'))}
                      </span>
                    }
                    {<span data-s-708bb6608="">{'·'}</span>}
                    {
                      <span data-s-708bb6608="">
                        {ui.text($.t('common.refresh'))}
                        {': '}
                        {ui.text(
                          $.props.lastUpdated
                            ? $.formatDateValue($.props.lastUpdated)
                            : $.t('common.unknown'),
                        )}
                      </span>
                    }
                    {$.props.autoRefreshEnabled && $.props.autoRefreshCountdown !== undefined ? (
                      <>
                        {<span data-s-708bb6608="">{'·'}</span>}
                        {
                          <span data-s-708bb6608="">
                            {ui.text(
                              $.t('admin.ops.autoRefreshRemaining', {
                                seconds: $.props.autoRefreshCountdown,
                              }),
                            )}
                          </span>
                        }
                      </>
                    ) : null}
                  </div>
                ) : null}
              </div>
            }
            {
              <div data-s-708bb6608="" className="views-admin-ops-components-ops-dashboard-header__panel-3">
                {!$.props.fullscreen ? (
                  <>
                    {
                      <Select
                        {...ui.props({
                          'data-s-708bb6608': '',
                          modelValue: ctx.props.platform,
                          options: $.platformOptions,
                          className: 'views-admin-ops-components-ops-dashboard-header__field',
                          onUpdateModelValue: $.handlePlatformChange,
                        })}
                      />
                    }
                    {
                      <Select
                        {...ui.props({
                          'data-s-708bb6608': '',
                          modelValue: ctx.props.groupId,
                          options: $.groupOptions,
                          className: 'views-admin-ops-components-ops-dashboard-header__field-2',
                          onUpdateModelValue: $.handleGroupChange,
                        })}
                      />
                    }
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-4"
                      />
                    }
                    {
                      <Select
                        {...ui.props({
                          'data-s-708bb6608': '',
                          modelValue: ctx.props.timeRange,
                          options: $.timeRangeOptions,
                          className: 'views-admin-ops-components-ops-dashboard-header__field-3',
                          onUpdateModelValue: $.handleTimeRangeChange,
                        })}
                      />
                    }
                  </>
                ) : null}
                {false ? (
                  <Select
                    {...ui.props({
                      'data-s-708bb6608': '',
                      modelValue: ctx.props.queryMode,
                      options: $.queryModeOptions,
                      className: 'views-admin-ops-components-ops-dashboard-header__field-4',
                      onUpdateModelValue: $.handleQueryModeChange,
                    })}
                  />
                ) : null}
                {!$.props.fullscreen ? (
                  <LiquidButton
                    {...ui.props({
                      'data-s-708bb6608': '',
                      variant: 'ghost',
                      type: 'button',
                      className: 'views-admin-ops-components-ops-dashboard-header__action',
                      disabled: ctx.props.loading,
                      title: $.t('common.refresh'),
                      onClick: $.handleToolbarRefresh,
                    })}
                  >
                    {
                      <svg
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: [
                            'views-admin-ops-components-ops-dashboard-header__icon-2',
                            {
                              'views-admin-ops-components-ops-dashboard-header__icon-9': ctx.props.loading,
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
                              'data-s-708bb6608': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                            })}
                          />
                        }
                      </svg>
                    }
                  </LiquidButton>
                ) : null}
                {!$.props.fullscreen ? (
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-4"
                  />
                ) : null}
                {!$.props.fullscreen ? (
                  <LiquidButton
                    {...ui.props({
                      'data-s-708bb6608': '',
                      variant: 'ghost',
                      type: 'button',
                      className: 'views-admin-ops-components-ops-dashboard-header__action-2',
                      title: $.t('admin.ops.alertRules.title'),
                      onClick: () => {
                        $.emit('openAlertRules')
                      },
                    })}
                  >
                    {
                      <svg
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__icon-2"
                        fill="none"
                        viewBox="0 0 24 24"
                        stroke="currentColor"
                      >
                        {
                          <path
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M15 17h5l-1.405-1.405A2.032 2.032 0 0118 14.158V11a6.002 6.002 0 00-4-5.659V5a2 2 0 10-4 0v.341C7.67 6.165 6 8.388 6 11v3.159c0 .538-.214 1.055-.595 1.436L4 17h5m6 0v1a3 3 0 11-6 0v-1m6 0H9',
                            })}
                          />
                        }
                      </svg>
                    }
                    {
                      <span
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__text-4"
                      >
                        {ui.text($.t('admin.ops.alertRules.manage'))}
                      </span>
                    }
                  </LiquidButton>
                ) : null}
                {!$.props.fullscreen ? (
                  <LiquidButton
                    {...ui.props({
                      'data-s-708bb6608': '',
                      variant: 'ghost',
                      type: 'button',
                      className: 'views-admin-ops-components-ops-dashboard-header__action-3',
                      title: $.t('admin.ops.settings.title'),
                      onClick: () => {
                        $.emit('openSettings')
                      },
                    })}
                  >
                    {
                      <svg
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__icon-2"
                        fill="none"
                        viewBox="0 0 24 24"
                        stroke="currentColor"
                      >
                        {
                          <path
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z',
                            })}
                          />
                        }
                        {
                          <path
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M15 12a3 3 0 11-6 0 3 3 0 016 0z',
                            })}
                          />
                        }
                      </svg>
                    }
                    {
                      <span
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__text-4"
                      >
                        {ui.text($.t('common.settings'))}
                      </span>
                    }
                  </LiquidButton>
                ) : null}
                {!$.props.fullscreen ? (
                  <LiquidButton
                    {...ui.props({
                      'data-s-708bb6608': '',
                      variant: 'ghost',
                      type: 'button',
                      className: 'views-admin-ops-components-ops-dashboard-header__action-4',
                      title: $.t('admin.ops.fullscreen.enter'),
                      onClick: () => {
                        $.emit('enterFullscreen')
                      },
                    })}
                  >
                    {
                      <svg
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__icon-2"
                        fill="none"
                        viewBox="0 0 24 24"
                        stroke="currentColor"
                      >
                        {
                          <path
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M4 8V4m0 0h4M4 4l5 5m11-1V4m0 0h-4m4 0l-5 5M4 16v4m0 0h4m-4 0l5-5m11 5l-5-5m5 5v-4m0 4h-4',
                            })}
                          />
                        }
                      </svg>
                    }
                  </LiquidButton>
                ) : null}
              </div>
            }
          </div>
        }
        {$.overview && !$.props.compact && !$.props.fullscreen ? (
          <section data-s-708bb6608="" className="ops-summary">
            {
              <dl data-s-708bb6608="" className="ops-summary__metrics">
                {
                  <div data-s-708bb6608="">
                    {<dt data-s-708bb6608="">{ui.text($.t('admin.ops.health'))}</dt>}
                    {
                      <dd {...ui.dom({ 'data-s-708bb6608': '', className: $.healthScoreClass })}>
                        {ui.text($.isSystemIdle ? $.t('admin.ops.idleStatus') : ($.healthScoreValue ?? '—'))}
                      </dd>
                    }
                  </div>
                }
                {
                  <div data-s-708bb6608="">
                    {<dt data-s-708bb6608="">{ui.text($.t('admin.ops.requestsTitle'))}</dt>}
                    {<dd data-s-708bb6608="">{ui.text($.totalRequestsLabel)}</dd>}
                  </div>
                }
                {
                  <div data-s-708bb6608="">
                    {<dt data-s-708bb6608="">{ui.text($.t('admin.ops.sla'))}</dt>}
                    {
                      <dd data-s-708bb6608="">
                        {ui.text($.slaPercent == null ? '—' : $.slaPercent.toFixed(2) + '%')}
                      </dd>
                    }
                  </div>
                }
                {
                  <div data-s-708bb6608="">
                    {<dt data-s-708bb6608="">{ui.text($.t('admin.ops.requestErrors'))}</dt>}
                    {
                      <dd data-s-708bb6608="">
                        {ui.text($.errorRatePercent == null ? '—' : $.errorRatePercent.toFixed(2) + '%')}
                      </dd>
                    }
                  </div>
                }
              </dl>
            }
            {
              <LiquidButton
                {...ui.props({
                  'data-s-708bb6608': '',
                  variant: 'ghost',
                  type: 'button',
                  className: 'ops-summary__toggle',
                  'aria-expanded': $.metricsExpanded,
                  onClick: () => {
                    $.metricsExpanded = !$.metricsExpanded
                  },
                })}
              >
                {ui.text($.t('admin.ops.metricDetails'))}{' '}
                {
                  <span data-s-708bb6608="" aria-hidden="true">
                    {ui.text($.metricsExpanded ? '−' : '+')}
                  </span>
                }
              </LiquidButton>
            }
          </section>
        ) : null}
        {$.props.fullscreen || $.metricsExpanded ? (
          <>
            {$.overview && !$.props.compact ? (
              <div data-s-708bb6608="" className="views-admin-ops-components-ops-dashboard-header__panel-5">
                {
                  <div
                    {...ui.dom({
                      'data-s-708bb6608': '',
                      className: [
                        'views-admin-ops-components-ops-dashboard-header__panel-67',
                        $.props.fullscreen
                          ? 'views-admin-ops-components-ops-dashboard-header__panel-66 card-body'
                          : 'views-admin-ops-components-ops-dashboard-header__panel-68',
                      ],
                    })}
                  >
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-6"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-7"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-8"
                              >
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-9"
                                  >
                                    {
                                      <h4
                                        data-s-708bb6608=""
                                        className="views-admin-ops-components-ops-dashboard-header__heading-2"
                                      >
                                        {
                                          <Icon
                                            {...ui.props({
                                              'data-s-708bb6608': '',
                                              name: 'brain',
                                              size: 'sm',
                                              className:
                                                'views-admin-ops-components-ops-dashboard-header__icon-3',
                                            })}
                                          />
                                        }{' '}
                                        {ui.text($.t('admin.ops.diagnosis.title'))}
                                      </h4>
                                    }
                                    {
                                      <div
                                        data-s-708bb6608=""
                                        className="views-admin-ops-components-ops-dashboard-header__panel-10"
                                      >
                                        {ui.list($.diagnosisReport, (item, idx) => (
                                          <div
                                            key={idx}
                                            data-s-708bb6608=""
                                            className="views-admin-ops-components-ops-dashboard-header__panel-11"
                                          >
                                            {
                                              <div
                                                data-s-708bb6608=""
                                                className="views-admin-ops-components-ops-dashboard-header__panel-12"
                                              >
                                                {item.type === 'critical' ? (
                                                  <svg
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__icon-4"
                                                    fill="currentColor"
                                                    viewBox="0 0 20 20"
                                                  >
                                                    {
                                                      <path
                                                        {...ui.dom({
                                                          'data-s-708bb6608': '',
                                                          fillRule: 'evenodd',
                                                          d: 'M10 18a8 8 0 100-16 8 8 0 000 16zM8.707 7.293a1 1 0 00-1.414 1.414L8.586 10l-1.293 1.293a1 1 0 101.414 1.414L10 11.414l1.293 1.293a1 1 0 001.414-1.414L11.414 10l1.293-1.293a1 1 0 00-1.414-1.414L10 8.586 8.707 7.293z',
                                                          clipRule: 'evenodd',
                                                        })}
                                                      />
                                                    }
                                                  </svg>
                                                ) : item.type === 'warning' ? (
                                                  <svg
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__icon-5"
                                                    fill="currentColor"
                                                    viewBox="0 0 20 20"
                                                  >
                                                    {
                                                      <path
                                                        {...ui.dom({
                                                          'data-s-708bb6608': '',
                                                          fillRule: 'evenodd',
                                                          d: 'M8.257 3.099c.765-1.36 2.722-1.36 3.486 0l5.58 9.92c.75 1.334-.213 2.98-1.742 2.98H4.42c-1.53 0-2.493-1.646-1.743-2.98l5.58-9.92zM11 13a1 1 0 11-2 0 1 1 0 012 0zm-1-8a1 1 0 00-1 1v3a1 1 0 002 0V6a1 1 0 00-1-1z',
                                                          clipRule: 'evenodd',
                                                        })}
                                                      />
                                                    }
                                                  </svg>
                                                ) : (
                                                  <svg
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__icon-6"
                                                    fill="currentColor"
                                                    viewBox="0 0 20 20"
                                                  >
                                                    {
                                                      <path
                                                        {...ui.dom({
                                                          'data-s-708bb6608': '',
                                                          fillRule: 'evenodd',
                                                          d: 'M18 10a8 8 0 11-16 0 8 8 0 0116 0zm-8-3a1 1 0 100 2 1 1 0 000-2zm-1 3a1 1 0 012 0v4a1 1 0 11-2 0v-4z',
                                                          clipRule: 'evenodd',
                                                        })}
                                                      />
                                                    }
                                                  </svg>
                                                )}
                                              </div>
                                            }
                                            {
                                              <div
                                                data-s-708bb6608=""
                                                className="views-admin-ops-components-ops-dashboard-header__panel-13"
                                              >
                                                {
                                                  <div
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__panel-14"
                                                  >
                                                    {ui.text(item.message)}
                                                  </div>
                                                }
                                                {
                                                  <div
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__panel-15"
                                                  >
                                                    {ui.text(item.impact)}
                                                  </div>
                                                }
                                                {item.action ? (
                                                  <div
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__panel-16"
                                                  >
                                                    {
                                                      <Icon
                                                        {...ui.props({
                                                          'data-s-708bb6608': '',
                                                          name: 'lightbulb',
                                                          size: 'xs',
                                                        })}
                                                      />
                                                    }{' '}
                                                    {ui.text(item.action)}
                                                  </div>
                                                ) : null}
                                              </div>
                                            }
                                          </div>
                                        ))}
                                      </div>
                                    }
                                    {
                                      <div
                                        data-s-708bb6608=""
                                        className="views-admin-ops-components-ops-dashboard-header__panel-17"
                                      >
                                        {ui.text($.t('admin.ops.diagnosis.footer'))}
                                      </div>
                                    }
                                  </div>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-18"
                              >
                                {
                                  <svg
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      width: $.circleSize,
                                      height: $.circleSize,
                                      className: 'views-admin-ops-components-ops-dashboard-header__icon-7',
                                    })}
                                  >
                                    {
                                      <circle
                                        {...ui.dom({
                                          'data-s-708bb6608': '',
                                          cx: $.circleSize / 2,
                                          cy: $.circleSize / 2,
                                          r: $.radius,
                                          strokeWidth: $.strokeWidth,
                                          fill: 'transparent',
                                          className:
                                            'views-admin-ops-components-ops-dashboard-header__circle',
                                          stroke: 'currentColor',
                                        })}
                                      />
                                    }
                                    {
                                      <circle
                                        {...ui.dom({
                                          'data-s-708bb6608': '',
                                          cx: $.circleSize / 2,
                                          cy: $.circleSize / 2,
                                          r: $.radius,
                                          strokeWidth: $.strokeWidth,
                                          fill: 'transparent',
                                          stroke: $.healthScoreColor,
                                          strokeLinecap: 'round',
                                          strokeDasharray: $.circumference,
                                          strokeDashoffset: $.dashOffset,
                                          className:
                                            'views-admin-ops-components-ops-dashboard-header__circle-2',
                                        })}
                                      />
                                    }
                                  </svg>
                                }
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-19"
                                  >
                                    {
                                      <span
                                        {...ui.dom({
                                          'data-s-708bb6608': '',
                                          className: [
                                            $.props.fullscreen
                                              ? 'views-admin-ops-components-ops-dashboard-header__text-19'
                                              : 'views-admin-ops-components-ops-dashboard-header__text-20',
                                            'views-admin-ops-components-ops-dashboard-header__text-21',
                                            $.healthScoreClass,
                                          ],
                                        })}
                                      >
                                        {ui.text(
                                          $.isSystemIdle
                                            ? $.t('admin.ops.idleStatus')
                                            : ($.overview.health_score ?? '--'),
                                        )}
                                      </span>
                                    }
                                    {
                                      <span
                                        {...ui.dom({
                                          'data-s-708bb6608': '',
                                          className: [
                                            $.props.fullscreen
                                              ? 'views-admin-ops-components-ops-dashboard-header__text-8'
                                              : 'views-admin-ops-components-ops-dashboard-header__text-22',
                                            'views-admin-ops-components-ops-dashboard-header__text-23',
                                          ],
                                        })}
                                      >
                                        {ui.text($.t('admin.ops.health'))}
                                      </span>
                                    }
                                  </div>
                                }
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-20"
                              >
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-21"
                                  >
                                    {ui.text($.t('admin.ops.healthCondition'))}{' '}
                                    {
                                      <HelpTooltip
                                        {...ui.props({
                                          'data-s-708bb6608': '',
                                          content: $.t('admin.ops.healthHelp'),
                                        })}
                                      />
                                    }
                                  </div>
                                }
                                {
                                  <div
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      className: [
                                        'views-admin-ops-components-ops-dashboard-header__panel-22',
                                        $.healthScoreClass,
                                      ],
                                    })}
                                  >
                                    {ui.text(
                                      $.isSystemIdle
                                        ? $.t('admin.ops.idleStatus')
                                        : typeof $.overview.health_score === 'number' &&
                                            $.overview.health_score >= 90
                                          ? $.t('admin.ops.healthyStatus')
                                          : $.t('admin.ops.riskyStatus'),
                                    )}
                                  </div>
                                }
                              </div>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-23"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-24"
                              >
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-25"
                                  >
                                    {
                                      <div
                                        data-s-708bb6608=""
                                        className="views-admin-ops-components-ops-dashboard-header__panel-26"
                                      >
                                        {
                                          <span
                                            data-s-708bb6608=""
                                            className="views-admin-ops-components-ops-dashboard-header__text-5"
                                          />
                                        }
                                        {
                                          <span
                                            data-s-708bb6608=""
                                            className="views-admin-ops-components-ops-dashboard-header__text-6"
                                          />
                                        }
                                      </div>
                                    }
                                    {
                                      <h3
                                        data-s-708bb6608=""
                                        className="views-admin-ops-components-ops-dashboard-header__heading-3"
                                      >
                                        {ui.text($.t('admin.ops.realtime.title'))}
                                      </h3>
                                    }
                                    {!$.props.fullscreen ? (
                                      <HelpTooltip
                                        {...ui.props({
                                          'data-s-708bb6608': '',
                                          content: $.t('admin.ops.tooltips.qps'),
                                        })}
                                      />
                                    ) : null}
                                  </div>
                                }
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-27"
                                  >
                                    {ui.list($.availableRealtimeWindows, (window) => (
                                      <LiquidButton
                                        key={window}
                                        {...ui.props({
                                          'data-s-708bb6608': '',
                                          variant: 'ghost',
                                          type: 'button',
                                          className: [
                                            'views-admin-ops-components-ops-dashboard-header__action-5',
                                            $.realtimeWindow === window
                                              ? 'views-admin-ops-components-ops-dashboard-header__action-9'
                                              : 'views-admin-ops-components-ops-dashboard-header__action-10',
                                          ],
                                          onClick: () => {
                                            $.realtimeWindow = window
                                          },
                                        })}
                                      >
                                        {ui.text(window)}
                                      </LiquidButton>
                                    ))}
                                  </div>
                                }
                              </div>
                            }
                            {
                              <div
                                {...ui.dom({
                                  'data-s-708bb6608': '',
                                  className: $.props.fullscreen
                                    ? 'views-admin-ops-components-ops-dashboard-header__panel-62'
                                    : 'views-admin-ops-components-ops-dashboard-header__panel-10',
                                })}
                              >
                                {
                                  <div data-s-708bb6608="">
                                    {
                                      <div
                                        {...ui.dom({
                                          'data-s-708bb6608': '',
                                          className: [
                                            $.props.fullscreen
                                              ? 'views-admin-ops-components-ops-dashboard-header__text-8'
                                              : 'views-admin-ops-components-ops-dashboard-header__text-22',
                                            'views-admin-ops-components-ops-dashboard-header__panel-69',
                                          ],
                                        })}
                                      >
                                        {ui.text($.t('admin.ops.current'))}
                                      </div>
                                    }
                                    {
                                      <div
                                        data-s-708bb6608=""
                                        className="views-admin-ops-components-ops-dashboard-header__panel-28"
                                      >
                                        {
                                          <div
                                            data-s-708bb6608=""
                                            className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                          >
                                            {
                                              <span
                                                {...ui.dom({
                                                  'data-s-708bb6608': '',
                                                  className: [
                                                    $.props.fullscreen
                                                      ? 'views-admin-ops-components-ops-dashboard-header__text-24'
                                                      : 'views-admin-ops-components-ops-dashboard-header__text-25',
                                                    'views-admin-ops-components-ops-dashboard-header__text-7',
                                                  ],
                                                })}
                                              >
                                                {ui.text($.displayRealTimeQps.toFixed(1))}
                                              </span>
                                            }
                                            {
                                              <span
                                                {...ui.dom({
                                                  'data-s-708bb6608': '',
                                                  className: [
                                                    $.props.fullscreen
                                                      ? 'views-admin-ops-components-ops-dashboard-header__text-26'
                                                      : 'views-admin-ops-components-ops-dashboard-header__text-8',
                                                    'views-admin-ops-components-ops-dashboard-header__text-27',
                                                  ],
                                                })}
                                              >
                                                {'QPS'}
                                              </span>
                                            }
                                          </div>
                                        }
                                        {
                                          <div
                                            data-s-708bb6608=""
                                            className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                          >
                                            {
                                              <span
                                                {...ui.dom({
                                                  'data-s-708bb6608': '',
                                                  className: [
                                                    $.props.fullscreen
                                                      ? 'views-admin-ops-components-ops-dashboard-header__text-24'
                                                      : 'views-admin-ops-components-ops-dashboard-header__text-25',
                                                    'views-admin-ops-components-ops-dashboard-header__text-7',
                                                  ],
                                                })}
                                              >
                                                {ui.text($.displayRealTimeTps.toFixed(1))}
                                              </span>
                                            }
                                            {
                                              <span
                                                {...ui.dom({
                                                  'data-s-708bb6608': '',
                                                  className: [
                                                    $.props.fullscreen
                                                      ? 'views-admin-ops-components-ops-dashboard-header__text-26'
                                                      : 'views-admin-ops-components-ops-dashboard-header__text-8',
                                                    'views-admin-ops-components-ops-dashboard-header__text-27',
                                                  ],
                                                })}
                                              >
                                                {ui.text($.t('admin.ops.tps'))}
                                              </span>
                                            }
                                          </div>
                                        }
                                      </div>
                                    }
                                  </div>
                                }
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-30"
                                  >
                                    {
                                      <div data-s-708bb6608="">
                                        {
                                          <div
                                            {...ui.dom({
                                              'data-s-708bb6608': '',
                                              className: [
                                                $.props.fullscreen
                                                  ? 'views-admin-ops-components-ops-dashboard-header__text-8'
                                                  : 'views-admin-ops-components-ops-dashboard-header__text-22',
                                                'views-admin-ops-components-ops-dashboard-header__panel-69',
                                              ],
                                            })}
                                          >
                                            {ui.text($.t('admin.ops.peak'))}
                                          </div>
                                        }
                                        {
                                          <div
                                            {...ui.dom({
                                              'data-s-708bb6608': '',
                                              className: [
                                                $.props.fullscreen
                                                  ? 'views-admin-ops-components-ops-dashboard-header__panel-70'
                                                  : 'views-admin-ops-components-ops-dashboard-header__text-26',
                                                'views-admin-ops-components-ops-dashboard-header__panel-71',
                                              ],
                                            })}
                                          >
                                            {
                                              <div
                                                data-s-708bb6608=""
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeQpsPeakLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-8"
                                                  >
                                                    {'QPS'}
                                                  </span>
                                                }
                                              </div>
                                            }
                                            {
                                              <div
                                                data-s-708bb6608=""
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeTpsPeakLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-8"
                                                  >
                                                    {ui.text($.t('admin.ops.tps'))}
                                                  </span>
                                                }
                                              </div>
                                            }
                                          </div>
                                        }
                                      </div>
                                    }
                                    {
                                      <div data-s-708bb6608="">
                                        {
                                          <div
                                            {...ui.dom({
                                              'data-s-708bb6608': '',
                                              className: [
                                                $.props.fullscreen
                                                  ? 'views-admin-ops-components-ops-dashboard-header__text-8'
                                                  : 'views-admin-ops-components-ops-dashboard-header__text-22',
                                                'views-admin-ops-components-ops-dashboard-header__panel-69',
                                              ],
                                            })}
                                          >
                                            {ui.text($.t('admin.ops.average'))}
                                          </div>
                                        }
                                        {
                                          <div
                                            {...ui.dom({
                                              'data-s-708bb6608': '',
                                              className: [
                                                $.props.fullscreen
                                                  ? 'views-admin-ops-components-ops-dashboard-header__panel-70'
                                                  : 'views-admin-ops-components-ops-dashboard-header__text-26',
                                                'views-admin-ops-components-ops-dashboard-header__panel-71',
                                              ],
                                            })}
                                          >
                                            {
                                              <div
                                                data-s-708bb6608=""
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeQpsAvgLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-8"
                                                  >
                                                    {'QPS'}
                                                  </span>
                                                }
                                              </div>
                                            }
                                            {
                                              <div
                                                data-s-708bb6608=""
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeTpsAvgLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
                                                    data-s-708bb6608=""
                                                    className="views-admin-ops-components-ops-dashboard-header__text-8"
                                                  >
                                                    {ui.text($.t('admin.ops.tps'))}
                                                  </span>
                                                }
                                              </div>
                                            }
                                          </div>
                                        }
                                      </div>
                                    }
                                  </div>
                                }
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-31"
                                  >
                                    {
                                      <svg
                                        {...ui.dom({
                                          'data-s-708bb6608': '',
                                          className:
                                            'views-admin-ops-components-ops-dashboard-header__icon-8',
                                          viewBox: '0 0 280 32',
                                          preserveAspectRatio: 'none',
                                        })}
                                      >
                                        {
                                          <path
                                            {...ui.dom({
                                              'data-s-708bb6608': '',
                                              d: 'M0 16 Q 20 16, 40 16 T 80 16 T 120 10 T 160 22 T 200 16 T 240 16 T 280 16',
                                              fill: 'none',
                                              stroke: '#3b82f6',
                                              strokeWidth: '2',
                                              vectorEffect: 'non-scaling-stroke',
                                            })}
                                          >
                                            {
                                              <animate
                                                {...ui.dom({
                                                  'data-s-708bb6608': '',
                                                  attributeName: 'd',
                                                  dur: '2s',
                                                  repeatCount: 'indefinite',
                                                  values:
                                                    'M0 16 Q 20 16, 40 16 T 80 16 T 120 10 T 160 22 T 200 16 T 240 16 T 280 16;\n                              M0 16 Q 20 16, 40 16 T 80 16 T 120 16 T 160 16 T 200 10 T 240 22 T 280 16;\n                              M0 16 Q 20 16, 40 16 T 80 16 T 120 16 T 160 16 T 200 16 T 240 16 T 280 16',
                                                  keyTimes: '0;0.5;1',
                                                })}
                                              />
                                            }
                                          </path>
                                        }
                                      </svg>
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-32"
                  >
                    {
                      <div
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 1;',
                        })}
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.requestsTitle'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      'data-s-708bb6608': '',
                                      content: $.t('admin.ops.tooltips.totalRequests'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  variant: 'ghost',
                                  className: 'views-admin-ops-components-ops-dashboard-header__action-6',
                                  type: 'button',
                                  onClick: () => {
                                    $.openDetails({
                                      title: $.t('admin.ops.requestDetails.title'),
                                    })
                                  },
                                })}
                              >
                                {ui.text($.t('admin.ops.requestDetails.details'))}
                              </LiquidButton>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-36"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.requests'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.totalRequestsLabel)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.tokens'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.totalTokensLabel)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avgQps'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.qpsAvgLabel)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avgTps'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.tpsAvgLabel)}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 2;',
                        })}
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-25"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.sla'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      'data-s-708bb6608': '',
                                      content: $.t('admin.ops.tooltips.sla'),
                                    })}
                                  />
                                ) : null}
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      className: [
                                        'views-admin-ops-components-ops-dashboard-header__text-12',
                                        $.getSLAThresholdLevel($.slaPercent) === 'critical'
                                          ? 'views-admin-ops-components-ops-dashboard-header__text-28'
                                          : $.getSLAThresholdLevel($.slaPercent) === 'warning'
                                            ? 'views-admin-ops-components-ops-dashboard-header__text-29'
                                            : 'views-admin-ops-components-ops-dashboard-header__text-18',
                                      ],
                                    })}
                                  />
                                }
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  variant: 'ghost',
                                  className: 'views-admin-ops-components-ops-dashboard-header__action-6',
                                  type: 'button',
                                  onClick: () => {
                                    $.openDetails({
                                      title: $.t('admin.ops.requestDetails.title'),
                                      kind: 'error',
                                    })
                                  },
                                })}
                              >
                                {ui.text($.t('admin.ops.requestDetails.details'))}
                              </LiquidButton>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-38',
                                $.getThresholdColorClass($.getSLAThresholdLevel($.slaPercent)),
                              ],
                            })}
                          >
                            {ui.text($.slaPercent == null ? '-' : `${$.slaPercent.toFixed(3)}%`)}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-39"
                          >
                            {
                              <div
                                {...ui.dom({
                                  'data-s-708bb6608': '',
                                  className: [
                                    'views-admin-ops-components-ops-dashboard-header__panel-40',
                                    $.getSLAThresholdLevel($.slaPercent) === 'critical'
                                      ? 'views-admin-ops-components-ops-dashboard-header__text-28'
                                      : $.getSLAThresholdLevel($.slaPercent) === 'warning'
                                        ? 'views-admin-ops-components-ops-dashboard-header__text-29'
                                        : 'views-admin-ops-components-ops-dashboard-header__text-18',
                                  ],
                                  style: {
                                    width: `${Math.max(($.slaPercent ?? 0) - 90, 0) * 10}%`,
                                  },
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-41"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.exceptions'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text(
                                      $.formatNumber(
                                        ($.overview.request_count_sla ?? 0) - ($.overview.success_count ?? 0),
                                      ),
                                    )}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 4;',
                        })}
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.latencyDuration'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      'data-s-708bb6608': '',
                                      content: $.t('admin.ops.tooltips.latency'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  variant: 'ghost',
                                  className: 'views-admin-ops-components-ops-dashboard-header__action-6',
                                  type: 'button',
                                  onClick: () => {
                                    $.openDetails({
                                      title: $.t('admin.ops.latencyDuration'),
                                      sort: 'duration_desc',
                                    })
                                  },
                                })}
                              >
                                {ui.text($.t('admin.ops.requestDetails.details'))}
                              </LiquidButton>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-42"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-43"
                              >
                                {ui.text($.durationP99Ms ?? '-')}
                              </div>
                            }
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-13"
                              >
                                {'ms (P99)'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-44"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P95:'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationP95Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P90:'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationP90Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P50:'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationP50Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avg'))}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationAvgMs ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.max'))}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationMaxMs ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 5;',
                        })}
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {'TTFT'}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      'data-s-708bb6608': '',
                                      content: $.t('admin.ops.tooltips.ttft'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  variant: 'ghost',
                                  className: 'views-admin-ops-components-ops-dashboard-header__action-6',
                                  type: 'button',
                                  onClick: () => {
                                    $.openDetails({
                                      title: $.t('admin.ops.ttftLabel'),
                                      sort: 'duration_desc',
                                    })
                                  },
                                })}
                              >
                                {ui.text($.t('admin.ops.requestDetails.details'))}
                              </LiquidButton>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-42"
                          >
                            {
                              <div
                                {...ui.dom({
                                  'data-s-708bb6608': '',
                                  className: [
                                    'views-admin-ops-components-ops-dashboard-header__panel-46',
                                    $.getThresholdColorClass($.getTTFTThresholdLevel($.ttftP99Ms)),
                                  ],
                                })}
                              >
                                {ui.text($.ttftP99Ms ?? '-')}
                              </div>
                            }
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-13"
                              >
                                {'ms (P99)'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-44"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P95:'}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      className: [
                                        'views-admin-ops-components-ops-dashboard-header__text-15',
                                        $.getThresholdColorClass($.getTTFTThresholdLevel($.ttftP95Ms)),
                                      ],
                                    })}
                                  >
                                    {ui.text($.ttftP95Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P90:'}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      className: [
                                        'views-admin-ops-components-ops-dashboard-header__text-15',
                                        $.getThresholdColorClass($.getTTFTThresholdLevel($.ttftP90Ms)),
                                      ],
                                    })}
                                  >
                                    {ui.text($.ttftP90Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P50:'}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      className: [
                                        'views-admin-ops-components-ops-dashboard-header__text-15',
                                        $.getThresholdColorClass($.getTTFTThresholdLevel($.ttftP50Ms)),
                                      ],
                                    })}
                                  >
                                    {ui.text($.ttftP50Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avg'))}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      className: [
                                        'views-admin-ops-components-ops-dashboard-header__text-15',
                                        $.getThresholdColorClass($.getTTFTThresholdLevel($.ttftAvgMs)),
                                      ],
                                    })}
                                  >
                                    {ui.text($.ttftAvgMs ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.max'))}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-708bb6608': '',
                                      className: [
                                        'views-admin-ops-components-ops-dashboard-header__text-15',
                                        $.getThresholdColorClass($.getTTFTThresholdLevel($.ttftMaxMs)),
                                      ],
                                    })}
                                  >
                                    {ui.text($.ttftMaxMs ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 3;',
                        })}
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.requestErrors'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      'data-s-708bb6608': '',
                                      content: $.t('admin.ops.tooltips.errors'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  variant: 'ghost',
                                  className: 'views-admin-ops-components-ops-dashboard-header__action-6',
                                  type: 'button',
                                  onClick: () => {
                                    $.openErrorDetails('request')
                                  },
                                })}
                              >
                                {ui.text($.t('admin.ops.requestDetails.details'))}
                              </LiquidButton>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-38',
                                $.getThresholdColorClass(
                                  $.getRequestErrorRateThresholdLevel($.errorRatePercent),
                                ),
                              ],
                            })}
                          >
                            {ui.text($.errorRatePercent == null ? '-' : `${$.errorRatePercent.toFixed(2)}%`)}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-47"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.errorCount'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.formatNumber($.overview.error_count_sla ?? 0))}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.businessLimited'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.formatNumber($.overview.business_limited_count ?? 0))}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          'data-s-708bb6608': '',
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 6;',
                        })}
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.upstreamErrors'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      'data-s-708bb6608': '',
                                      content: $.t('admin.ops.tooltips.upstreamErrors'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  variant: 'ghost',
                                  className: 'views-admin-ops-components-ops-dashboard-header__action-6',
                                  type: 'button',
                                  onClick: () => {
                                    $.openErrorDetails('upstream')
                                  },
                                })}
                              >
                                {ui.text($.t('admin.ops.requestDetails.details'))}
                              </LiquidButton>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-38',
                                $.getThresholdColorClass(
                                  $.getUpstreamErrorRateThresholdLevel($.upstreamErrorRatePercent),
                                ),
                              ],
                            })}
                          >
                            {ui.text(
                              $.upstreamErrorRatePercent == null
                                ? '-'
                                : `${$.upstreamErrorRatePercent.toFixed(2)}%`,
                            )}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-47"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.errorCountExcl429529'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text(
                                      $.formatNumber($.overview.upstream_error_count_excl_429_529 ?? 0),
                                    )}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'429/529:'}
                                  </span>
                                }
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text(
                                      $.formatNumber(
                                        ($.overview.upstream_429_count ?? 0) +
                                          ($.overview.upstream_529_count ?? 0),
                                      ),
                                    )}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.overview && !$.props.compact ? (
              <div
                data-s-708bb6608=""
                className="views-admin-ops-components-ops-dashboard-header__panel-33"
                data-testid="output-tps-card"
              >
                {
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-35"
                  >
                    {
                      <span
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__text-9"
                      >
                        {ui.text($.t('admin.ops.outputTps'))}
                      </span>
                    }
                    {!$.props.fullscreen ? (
                      <HelpTooltip
                        {...ui.props({
                          'data-s-708bb6608': '',
                          content: $.t('admin.ops.tooltips.outputTps'),
                        })}
                      />
                    ) : null}
                  </div>
                }
                {
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-47"
                  >
                    {ui.list(['p5', 'p10', 'p50', 'avg'] as const, (metric) => (
                      <div
                        key={metric}
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-37"
                      >
                        {
                          <span
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__text-10"
                          >
                            {ui.text(metric.toUpperCase())}
                          </span>
                        }
                        {
                          <span
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: 'views-admin-ops-components-ops-dashboard-header__text-11',
                              'data-testid': `output-tps-${metric}`,
                            })}
                          >
                            {ui.text($.overview!.output_tps?.[metric]?.toFixed(1) ?? '-')}
                            {' tok/s'}
                          </span>
                        }
                      </div>
                    ))}
                  </div>
                }
                {
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                    data-testid="output-tps-samples"
                  >
                    {ui.text(
                      $.t('admin.ops.outputTpsSamples', {
                        count:
                          $.overview.output_tps == null
                            ? '-'
                            : $.formatNumber($.overview.output_tps.sample_count),
                      }),
                    )}
                  </div>
                }
              </div>
            ) : null}
            {$.overview && !$.props.compact ? (
              <div data-s-708bb6608="" className="views-admin-ops-components-ops-dashboard-header__panel-48">
                {
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-49"
                  >
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {'CPU'}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  content: $.t('admin.ops.tooltips.cpu'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-52',
                                $.cpuPercentClass,
                              ],
                            })}
                          >
                            {ui.text($.cpuPercentValue == null ? '-' : `${$.cpuPercentValue.toFixed(1)}%`)}
                          </div>
                        }
                        {!$.props.fullscreen ? (
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('common.warning'))}
                            {' 80% · '}
                            {ui.text($.t('common.critical'))}
                            {' 95% '}
                          </div>
                        ) : null}
                      </div>
                    }
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {ui.text($.t('admin.ops.memory'))}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  content: $.t('admin.ops.tooltips.memory'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-52',
                                $.memPercentClass,
                              ],
                            })}
                          >
                            {ui.text($.memPercentValue == null ? '-' : `${$.memPercentValue.toFixed(1)}%`)}
                          </div>
                        }
                        {!$.props.fullscreen ? (
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text(
                              $.systemMetrics?.memory_used_mb == null ||
                                $.systemMetrics?.memory_total_mb == null
                                ? '-'
                                : `${$.formatMemorySizeMB($.systemMetrics.memory_used_mb)} / ${$.formatMemorySizeMB($.systemMetrics.memory_total_mb)}`,
                            )}
                          </div>
                        ) : null}
                      </div>
                    }
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {ui.text($.t('admin.ops.db'))}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  content: $.t('admin.ops.tooltips.db'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-52',
                                $.dbMiddleClass,
                              ],
                            })}
                          >
                            {ui.text($.dbMiddleLabel)}
                          </div>
                        }
                        {!$.props.fullscreen ? (
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('admin.ops.conns'))} {ui.text($.dbConnOpenValue ?? '-')}
                            {' / '}
                            {ui.text($.dbMaxOpenConnsValue ?? '-')}
                            {' · '}
                            {ui.text($.t('admin.ops.active'))} {ui.text($.dbConnActiveValue ?? '-')}
                            {' · '}
                            {ui.text($.t('admin.ops.idle'))} {ui.text($.dbConnIdleValue ?? '-')}{' '}
                            {$.dbConnWaitingValue != null ? (
                              <span data-s-708bb6608="">
                                {' · '}
                                {ui.text($.t('admin.ops.waiting'))} {ui.text($.dbConnWaitingValue)}
                              </span>
                            ) : null}
                          </div>
                        ) : null}
                      </div>
                    }
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {'Redis'}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  content: $.t('admin.ops.tooltips.redis'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-52',
                                $.redisMiddleClass,
                              ],
                            })}
                          >
                            {ui.text($.redisMiddleLabel)}
                          </div>
                        }
                        {!$.props.fullscreen ? (
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('admin.ops.conns'))} {ui.text($.redisConnTotalValue ?? '-')}
                            {' / '}
                            {ui.text($.redisPoolSizeValue ?? '-')}{' '}
                            {$.redisConnActiveValue != null ? (
                              <span data-s-708bb6608="">
                                {' · '}
                                {ui.text($.t('admin.ops.active'))} {ui.text($.redisConnActiveValue)}
                              </span>
                            ) : null}
                            {$.redisConnIdleValue != null ? (
                              <span data-s-708bb6608="">
                                {' · '}
                                {ui.text($.t('admin.ops.idle'))} {ui.text($.redisConnIdleValue)}
                              </span>
                            ) : null}
                          </div>
                        ) : null}
                      </div>
                    }
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {ui.text($.t('admin.ops.goroutines'))}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  content: $.t('admin.ops.tooltips.goroutines'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-52',
                                $.goroutineStatusClass,
                              ],
                            })}
                          >
                            {ui.text($.goroutineStatusLabel)}
                          </div>
                        }
                        {!$.props.fullscreen ? (
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('admin.ops.current'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.goroutineCountValue ?? '-')}
                              </span>
                            }
                            {' · '}
                            {ui.text($.t('common.warning'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.goroutinesWarnThreshold)}
                              </span>
                            }
                            {' · '}
                            {ui.text($.t('common.critical'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.goroutinesCriticalThreshold)}
                              </span>
                            }
                            {$.systemMetrics?.concurrency_queue_depth != null ? (
                              <span data-s-708bb6608="">
                                {' · '}
                                {ui.text($.t('admin.ops.queue'))}{' '}
                                {
                                  <span
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__text-16"
                                  >
                                    {ui.text($.systemMetrics.concurrency_queue_depth)}
                                  </span>
                                }
                              </span>
                            ) : null}
                          </div>
                        ) : null}
                      </div>
                    }
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-54"
                          >
                            {
                              <div
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <div
                                    data-s-708bb6608=""
                                    className="views-admin-ops-components-ops-dashboard-header__panel-51"
                                  >
                                    {ui.text($.t('admin.ops.jobs'))}
                                  </div>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      'data-s-708bb6608': '',
                                      content: $.t('admin.ops.tooltips.jobs'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-708bb6608': '',
                                  variant: 'ghost',
                                  className: 'views-admin-ops-components-ops-dashboard-header__action-6',
                                  type: 'button',
                                  onClick: $.openJobsDetails,
                                })}
                              >
                                {ui.text($.t('admin.ops.requestDetails.details'))}
                              </LiquidButton>
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
                              'data-s-708bb6608': '',
                              className: [
                                'views-admin-ops-components-ops-dashboard-header__panel-52',
                                $.jobsStatusClass,
                              ],
                            })}
                          >
                            {ui.text($.jobsStatusLabel)}
                          </div>
                        }
                        {!$.props.fullscreen ? (
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('common.total'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.jobHeartbeats.length)}
                              </span>
                            }
                            {' · '}
                            {ui.text($.t('common.warning'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.jobsWarnCount)}
                              </span>
                            }
                          </div>
                        ) : null}
                      </div>
                    }
                  </div>
                }
              </div>
            ) : null}
          </>
        ) : null}
        {
          <BaseDialog
            {...ui.props({
              'data-s-708bb6608': '',
              show: $.showJobsDetails,
              title: $.t('admin.ops.jobs'),
              width: 'wide',
              onClose: () => {
                $.showJobsDetails = false
              },
            })}
          >
            {!$.jobHeartbeats.length ? (
              <div data-s-708bb6608="" className="views-admin-ops-components-ops-dashboard-header__panel-55">
                {ui.text($.t('admin.ops.noData'))}
              </div>
            ) : (
              <div data-s-708bb6608="" className="views-admin-ops-components-ops-dashboard-header__panel-10">
                {ui.list($.jobHeartbeats, (hb) => (
                  <div
                    key={hb.job_name}
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-56"
                  >
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-57"
                      >
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-58"
                          >
                            {ui.text(hb.job_name)}
                          </div>
                        }
                        {
                          <div
                            data-s-708bb6608=""
                            className="views-admin-ops-components-ops-dashboard-header__panel-59"
                          >
                            {hb.last_duration_ms != null ? (
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text(hb.last_duration_ms)}
                                {'ms'}
                              </span>
                            ) : null}
                            {<span data-s-708bb6608="">{ui.text($.formatTimeShort(hb.updated_at))}</span>}
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-60"
                      >
                        {
                          <div data-s-708bb6608="">
                            {ui.text($.t('admin.ops.lastSuccess'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.formatTimeShort(hb.last_success_at))}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div data-s-708bb6608="">
                            {ui.text($.t('admin.ops.lastError'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.formatTimeShort(hb.last_error_at))}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div data-s-708bb6608="">
                            {ui.text($.t('admin.ops.result'))}{' '}
                            {
                              <span
                                data-s-708bb6608=""
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text(hb.last_result || '-')}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    }
                    {hb.last_error ? (
                      <div
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__panel-61"
                      >
                        {ui.text(hb.last_error)}
                      </div>
                    ) : null}
                  </div>
                ))}
              </div>
            )}
          </BaseDialog>
        }
        {
          <BaseDialog
            {...ui.props({
              'data-s-708bb6608': '',
              show: $.showCustomTimeRangeDialog,
              title: $.t('admin.ops.timeRange.custom'),
              width: 'narrow',
              onClose: $.handleCustomTimeRangeCancel,
            })}
          >
            {
              <div data-s-708bb6608="" className="views-admin-ops-components-ops-dashboard-header__panel-62">
                {
                  <div data-s-708bb6608="">
                    {
                      <label
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__label"
                      >
                        {ui.text($.t('admin.ops.customTimeRange.startTime'))}
                      </label>
                    }
                    {
                      <DateTimePicker
                        {...ui.props({
                          'data-s-708bb6608': '',
                          type: 'datetime-local',
                          className: 'views-admin-ops-components-ops-dashboard-header__field-5',
                          modelValue: $.customStartTimeInput,
                          onUpdateModelValue: ($next: any) => {
                            $.customStartTimeInput = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
                {
                  <div data-s-708bb6608="">
                    {
                      <label
                        data-s-708bb6608=""
                        className="views-admin-ops-components-ops-dashboard-header__label"
                      >
                        {ui.text($.t('admin.ops.customTimeRange.endTime'))}
                      </label>
                    }
                    {
                      <DateTimePicker
                        {...ui.props({
                          'data-s-708bb6608': '',
                          type: 'datetime-local',
                          className: 'views-admin-ops-components-ops-dashboard-header__field-5',
                          modelValue: $.customEndTimeInput,
                          onUpdateModelValue: ($next: any) => {
                            $.customEndTimeInput = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
                {
                  <div
                    data-s-708bb6608=""
                    className="views-admin-ops-components-ops-dashboard-header__panel-63"
                  >
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-708bb6608': '',
                          variant: 'ghost',
                          type: 'button',
                          className: 'views-admin-ops-components-ops-dashboard-header__action-7',
                          onClick: $.handleCustomTimeRangeCancel,
                        })}
                      >
                        {ui.text($.t('common.cancel'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-708bb6608': '',
                          variant: 'ghost',
                          type: 'button',
                          className: 'views-admin-ops-components-ops-dashboard-header__action-8',
                          onClick: $.handleCustomTimeRangeConfirm,
                        })}
                      >
                        {ui.text($.t('common.confirm'))}
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            }
          </BaseDialog>
        }
      </div>
    )
  },
)
