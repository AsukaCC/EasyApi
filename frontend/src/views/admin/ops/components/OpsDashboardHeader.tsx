import { LiquidButton, LiquidCard } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, onUnmounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import HelpTooltip from '@/components/common/HelpTooltip'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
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

import * as ui from '@/ui/view'

export default ui.view(
  'OpsDashboardHeader',
  ['overview', 'platform', 'groupId', 'timeRange', 'thresholds', 'refreshToken', 'fullscreen'],
  ['onOpenRequestDetails', 'onOpenErrorDetails'],
  ['fullscreen'],
  (ctx) => {
    type RealtimeWindow = '1min' | '5min' | '30min' | '1h'

    interface Props {
      overview?: OpsDashboardOverview | null
      platform: string
      groupId: string | null
      timeRange: string
      thresholds?: OpsMetricThresholds | null
      refreshToken: number
      fullscreen?: boolean
    }

    interface Emits {
      (e: 'openRequestDetails', preset?: OpsRequestDetailsPreset): void
      (e: 'openErrorDetails', kind: 'request' | 'upstream'): void
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<Emits>()

    const { t } = useI18n()
    const adminSettingsStore = useAdminSettingsStore()

    const metricsExpanded = ref(false)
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

    watch(() => props.timeRange, () => { realtimeWindow.value = '1min' })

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
    let summaryRequest: AbortController | undefined
    async function loadRealtimeTrafficSummary() {
      summaryRequest?.abort()
      if ((!props.fullscreen && !metricsExpanded.value) || !adminSettingsStore.opsRealtimeMonitoringEnabled) {
        realtimeTrafficSummary.value = null
        return
      }
      const controller = new AbortController()
      summaryRequest = controller
      try {
        const res = await opsAPI.getRealtimeTrafficSummary(
          realtimeWindow.value, props.platform, props.groupId, { signal: controller.signal },
        )
        if (controller.signal.aborted) return
        if (res?.enabled === false) adminSettingsStore.setOpsRealtimeMonitoringEnabledLocal(false)
        realtimeTrafficSummary.value = res?.summary ?? null
      } catch {
        if (!controller.signal.aborted) realtimeTrafficSummary.value = null
      }
    }

    watch(
      () => [realtimeWindow.value, props.platform, props.groupId, props.refreshToken,
        adminSettingsStore.opsRealtimeMonitoringEnabled, props.fullscreen, metricsExpanded.value] as const,
      loadRealtimeTrafficSummary, { immediate: true },
    )
    onUnmounted(() => summaryRequest?.abort())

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

    function openJobsDetails() {
      showJobsDetails.value = true
    }

    const $ = ui.bindings({
      props,
      t,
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
    })
    return () => (
      <div
        {...ui.dom({
          className: $.props.fullscreen
            ? 'views-admin-ops-components-ops-dashboard-header__panel-64 views-admin-ops-components-ops-dashboard-header__panel-65'
            : 'page-stack',
        })}
      >
        {$.overview && !$.props.fullscreen ? (
          <LiquidCard glass={false} className="gap-3 p-4 sm:p-5">
            {!$.metricsExpanded && (
              <dl className="grid min-w-0 grid-cols-2 gap-4 sm:grid-cols-4">
                {[
                  ['health', $.isSystemIdle ? t('admin.ops.idleStatus') : ($.healthScoreValue ?? '—')],
                  ['requestsTitle', $.totalRequestsLabel],
                  ['sla', $.slaPercent == null ? '—' : $.slaPercent.toFixed(2) + '%'],
                  ['requestErrors', $.errorRatePercent == null || $.isSystemIdle ? '—' : $.errorRatePercent.toFixed(2) + '%'],
                ].map(([key, value]) => (
                  <div key={key} className="min-w-0">
                    <dt className="text-xs text-muted-foreground">{t('admin.ops.' + key)}</dt>
                    <dd className={`mt-1 break-words text-xl font-semibold tabular-nums ${key === 'health' ? $.healthScoreClass : ''}`}>
                      {value}
                    </dd>
                  </div>
                ))}
              </dl>
            )}
            <LiquidButton variant="ghost" size="sm" type="button" className="self-start"
              aria-expanded={$.metricsExpanded} onClick={() => { $.metricsExpanded = !$.metricsExpanded }}>
              {t('admin.ops.metricDetails')}
              <Icon name={$.metricsExpanded ? 'chevronUp' : 'chevronDown'} size="sm" />
            </LiquidButton>
          </LiquidCard>
        ) : null}
        {$.props.fullscreen || $.metricsExpanded ? (
          <>
            {$.overview ? (
              <div className="views-admin-ops-components-ops-dashboard-header__panel-5">
                {
                  <div
                    {...ui.dom({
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
                        className="views-admin-ops-components-ops-dashboard-header__panel-6"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-7"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-8"
                              >
                                {
                                  <div
                                    className="views-admin-ops-components-ops-dashboard-header__panel-9"
                                  >
                                    {
                                      <h4
                                        className="views-admin-ops-components-ops-dashboard-header__heading-2"
                                      >
                                        {
                                          <Icon
                                            {...ui.props({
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
                                        className="views-admin-ops-components-ops-dashboard-header__panel-10"
                                      >
                                        {ui.list($.diagnosisReport, (item, idx) => (
                                          <div
                                            key={idx}
                                            className="views-admin-ops-components-ops-dashboard-header__panel-11"
                                          >
                                            {
                                              <div
                                                className="views-admin-ops-components-ops-dashboard-header__panel-12"
                                              >
                                                {item.type === 'critical' ? (
                                                  <svg
                                                    className="views-admin-ops-components-ops-dashboard-header__icon-4"
                                                    fill="currentColor"
                                                    viewBox="0 0 20 20"
                                                  >
                                                    {
                                                      <path
                                                        {...ui.dom({
                                                          fillRule: 'evenodd',
                                                          d: 'M10 18a8 8 0 100-16 8 8 0 000 16zM8.707 7.293a1 1 0 00-1.414 1.414L8.586 10l-1.293 1.293a1 1 0 101.414 1.414L10 11.414l1.293 1.293a1 1 0 001.414-1.414L11.414 10l1.293-1.293a1 1 0 00-1.414-1.414L10 8.586 8.707 7.293z',
                                                          clipRule: 'evenodd',
                                                        })}
                                                      />
                                                    }
                                                  </svg>
                                                ) : item.type === 'warning' ? (
                                                  <svg
                                                    className="views-admin-ops-components-ops-dashboard-header__icon-5"
                                                    fill="currentColor"
                                                    viewBox="0 0 20 20"
                                                  >
                                                    {
                                                      <path
                                                        {...ui.dom({
                                                          fillRule: 'evenodd',
                                                          d: 'M8.257 3.099c.765-1.36 2.722-1.36 3.486 0l5.58 9.92c.75 1.334-.213 2.98-1.742 2.98H4.42c-1.53 0-2.493-1.646-1.743-2.98l5.58-9.92zM11 13a1 1 0 11-2 0 1 1 0 012 0zm-1-8a1 1 0 00-1 1v3a1 1 0 002 0V6a1 1 0 00-1-1z',
                                                          clipRule: 'evenodd',
                                                        })}
                                                      />
                                                    }
                                                  </svg>
                                                ) : (
                                                  <svg
                                                    className="views-admin-ops-components-ops-dashboard-header__icon-6"
                                                    fill="currentColor"
                                                    viewBox="0 0 20 20"
                                                  >
                                                    {
                                                      <path
                                                        {...ui.dom({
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
                                                className="views-admin-ops-components-ops-dashboard-header__panel-13"
                                              >
                                                {
                                                  <div
                                                    className="views-admin-ops-components-ops-dashboard-header__panel-14"
                                                  >
                                                    {ui.text(item.message)}
                                                  </div>
                                                }
                                                {
                                                  <div
                                                    className="views-admin-ops-components-ops-dashboard-header__panel-15"
                                                  >
                                                    {ui.text(item.impact)}
                                                  </div>
                                                }
                                                {item.action ? (
                                                  <div
                                                    className="views-admin-ops-components-ops-dashboard-header__panel-16"
                                                  >
                                                    {
                                                      <Icon
                                                        {...ui.props({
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
                                className="views-admin-ops-components-ops-dashboard-header__panel-18"
                              >
                                {
                                  <svg
                                    {...ui.dom({
                                      width: $.circleSize,
                                      height: $.circleSize,
                                      className: 'views-admin-ops-components-ops-dashboard-header__icon-7',
                                    })}
                                  >
                                    {
                                      <circle
                                        {...ui.dom({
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
                                    className="views-admin-ops-components-ops-dashboard-header__panel-19"
                                  >
                                    {
                                      <span
                                        {...ui.dom({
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
                                className="views-admin-ops-components-ops-dashboard-header__panel-20"
                              >
                                {
                                  <div
                                    className="views-admin-ops-components-ops-dashboard-header__panel-21"
                                  >
                                    {ui.text($.t('admin.ops.healthCondition'))}{' '}
                                    {
                                      <HelpTooltip
                                        {...ui.props({
                                          content: $.t('admin.ops.healthHelp'),
                                        })}
                                      />
                                    }
                                  </div>
                                }
                                {
                                  <div
                                    {...ui.dom({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-23"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-24"
                              >
                                {
                                  <div
                                    className="views-admin-ops-components-ops-dashboard-header__panel-25"
                                  >
                                    {
                                      <div
                                        className="views-admin-ops-components-ops-dashboard-header__panel-26"
                                      >
                                        {
                                          <span
                                            className="views-admin-ops-components-ops-dashboard-header__text-5"
                                          />
                                        }
                                        {
                                          <span
                                            className="views-admin-ops-components-ops-dashboard-header__text-6"
                                          />
                                        }
                                      </div>
                                    }
                                    {
                                      <h3
                                        className="views-admin-ops-components-ops-dashboard-header__heading-3"
                                      >
                                        {ui.text($.t('admin.ops.realtime.title'))}
                                      </h3>
                                    }
                                    {!$.props.fullscreen ? (
                                      <HelpTooltip
                                        {...ui.props({
                                          content: $.t('admin.ops.tooltips.qps'),
                                        })}
                                      />
                                    ) : null}
                                  </div>
                                }
                                {
                                  <div
                                    className="views-admin-ops-components-ops-dashboard-header__panel-27"
                                  >
                                    {ui.list($.availableRealtimeWindows, (window) => (
                                      <LiquidButton
                                        key={window}
                                        {...ui.props({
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
                                  className: $.props.fullscreen
                                    ? 'views-admin-ops-components-ops-dashboard-header__panel-62'
                                    : 'views-admin-ops-components-ops-dashboard-header__panel-10',
                                })}
                              >
                                {
                                  <div>
                                    {
                                      <div
                                        {...ui.dom({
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
                                        className="views-admin-ops-components-ops-dashboard-header__panel-28"
                                      >
                                        {
                                          <div
                                            className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                          >
                                            {
                                              <span
                                                {...ui.dom({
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
                                            className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                          >
                                            {
                                              <span
                                                {...ui.dom({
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
                                    className="views-admin-ops-components-ops-dashboard-header__panel-30"
                                  >
                                    {
                                      <div>
                                        {
                                          <div
                                            {...ui.dom({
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
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeQpsPeakLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
                                                    className="views-admin-ops-components-ops-dashboard-header__text-8"
                                                  >
                                                    {'QPS'}
                                                  </span>
                                                }
                                              </div>
                                            }
                                            {
                                              <div
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeTpsPeakLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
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
                                      <div>
                                        {
                                          <div
                                            {...ui.dom({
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
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeQpsAvgLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
                                                    className="views-admin-ops-components-ops-dashboard-header__text-8"
                                                  >
                                                    {'QPS'}
                                                  </span>
                                                }
                                              </div>
                                            }
                                            {
                                              <div
                                                className="views-admin-ops-components-ops-dashboard-header__panel-29"
                                              >
                                                {
                                                  <span
                                                    className="views-admin-ops-components-ops-dashboard-header__text-7"
                                                  >
                                                    {ui.text($.realtimeTpsAvgLabel)}
                                                  </span>
                                                }
                                                {
                                                  <span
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
                    className="views-admin-ops-components-ops-dashboard-header__panel-32"
                  >
                    {
                      <div
                        {...ui.dom({
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 1;',
                        })}
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.requestsTitle'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      content: $.t('admin.ops.tooltips.totalRequests'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-36"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.requests'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.totalRequestsLabel)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.tokens'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.totalTokensLabel)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avgQps'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.qpsAvgLabel)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avgTps'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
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
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 2;',
                        })}
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-25"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.sla'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      content: $.t('admin.ops.tooltips.sla'),
                                    })}
                                  />
                                ) : null}
                                {
                                  <span
                                    {...ui.dom({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-39"
                          >
                            {
                              <div
                                {...ui.dom({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-41"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.exceptions'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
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
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 4;',
                        })}
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.latencyDuration'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      content: $.t('admin.ops.tooltips.latency'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-42"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-43"
                              >
                                {ui.text($.durationP99Ms ?? '-')}
                              </div>
                            }
                            {
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-13"
                              >
                                {'ms (P99)'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-44"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P95:'}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationP95Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P90:'}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationP90Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P50:'}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationP50Ms ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avg'))}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationAvgMs ?? '-')}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.max'))}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.durationMaxMs ?? '-')}
                                  </span>
                                }
                                {
                                  <span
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
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 5;',
                        })}
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {'TTFT'}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      content: $.t('admin.ops.tooltips.ttft'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-42"
                          >
                            {
                              <div
                                {...ui.dom({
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
                                className="views-admin-ops-components-ops-dashboard-header__text-13"
                              >
                                {'ms (P99)'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-44"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P95:'}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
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
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P90:'}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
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
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'P50:'}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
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
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.avg'))}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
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
                                    className="views-admin-ops-components-ops-dashboard-header__text-14"
                                  >
                                    {'ms'}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-45"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.max'))}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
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
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 3;',
                        })}
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.requestErrors'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      content: $.t('admin.ops.tooltips.errors'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-47"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.errorCount'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-11"
                                  >
                                    {ui.text($.formatNumber($.overview.error_count_sla ?? 0))}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.businessLimited'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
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
                          className: 'views-admin-ops-components-ops-dashboard-header__panel-33',
                          style: 'order: 6;',
                        })}
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-34"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-9"
                                  >
                                    {ui.text($.t('admin.ops.upstreamErrors'))}
                                  </span>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      content: $.t('admin.ops.tooltips.upstreamErrors'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-47"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {ui.text($.t('admin.ops.errorCountExcl429529'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span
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
                                className="views-admin-ops-components-ops-dashboard-header__panel-37"
                              >
                                {
                                  <span
                                    className="views-admin-ops-components-ops-dashboard-header__text-10"
                                  >
                                    {'429/529:'}
                                  </span>
                                }
                                {
                                  <span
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
            {$.overview ? (
              <div
                className="views-admin-ops-components-ops-dashboard-header__panel-33"
                data-testid="output-tps-card"
              >
                {
                  <div
                    className="views-admin-ops-components-ops-dashboard-header__panel-35"
                  >
                    {
                      <span
                        className="views-admin-ops-components-ops-dashboard-header__text-9"
                      >
                        {ui.text($.t('admin.ops.outputTps'))}
                      </span>
                    }
                    {!$.props.fullscreen ? (
                      <HelpTooltip
                        {...ui.props({
                          content: $.t('admin.ops.tooltips.outputTps'),
                        })}
                      />
                    ) : null}
                  </div>
                }
                {
                  <div
                    className="views-admin-ops-components-ops-dashboard-header__panel-47"
                  >
                    {ui.list(['p5', 'p10', 'p50', 'avg'] as const, (metric) => (
                      <div
                        key={metric}
                        className="views-admin-ops-components-ops-dashboard-header__panel-37"
                      >
                        {
                          <span
                            className="views-admin-ops-components-ops-dashboard-header__text-10"
                          >
                            {ui.text(metric.toUpperCase())}
                          </span>
                        }
                        {
                          <span
                            {...ui.dom({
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
            {$.overview ? (
              <div className="views-admin-ops-components-ops-dashboard-header__panel-48">
                {
                  <div
                    className="views-admin-ops-components-ops-dashboard-header__panel-49"
                  >
                    {
                      <div
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {'CPU'}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  content: $.t('admin.ops.tooltips.cpu'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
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
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {ui.text($.t('admin.ops.memory'))}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  content: $.t('admin.ops.tooltips.memory'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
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
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {ui.text($.t('admin.ops.db'))}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  content: $.t('admin.ops.tooltips.db'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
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
                              <span>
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
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {'Redis'}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  content: $.t('admin.ops.tooltips.redis'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('admin.ops.conns'))} {ui.text($.redisConnTotalValue ?? '-')}
                            {' / '}
                            {ui.text($.redisPoolSizeValue ?? '-')}{' '}
                            {$.redisConnActiveValue != null ? (
                              <span>
                                {' · '}
                                {ui.text($.t('admin.ops.active'))} {ui.text($.redisConnActiveValue)}
                              </span>
                            ) : null}
                            {$.redisConnIdleValue != null ? (
                              <span>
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
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-35"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-51"
                              >
                                {ui.text($.t('admin.ops.goroutines'))}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <HelpTooltip
                                {...ui.props({
                                  content: $.t('admin.ops.tooltips.goroutines'),
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {
                          <div
                            {...ui.dom({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('admin.ops.current'))}{' '}
                            {
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.goroutineCountValue ?? '-')}
                              </span>
                            }
                            {' · '}
                            {ui.text($.t('common.warning'))}{' '}
                            {
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.goroutinesWarnThreshold)}
                              </span>
                            }
                            {' · '}
                            {ui.text($.t('common.critical'))}{' '}
                            {
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.goroutinesCriticalThreshold)}
                              </span>
                            }
                            {$.systemMetrics?.concurrency_queue_depth != null ? (
                              <span>
                                {' · '}
                                {ui.text($.t('admin.ops.queue'))}{' '}
                                {
                                  <span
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
                        className="views-admin-ops-components-ops-dashboard-header__panel-50"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-54"
                          >
                            {
                              <div
                                className="views-admin-ops-components-ops-dashboard-header__panel-35"
                              >
                                {
                                  <div
                                    className="views-admin-ops-components-ops-dashboard-header__panel-51"
                                  >
                                    {ui.text($.t('admin.ops.jobs'))}
                                  </div>
                                }
                                {!$.props.fullscreen ? (
                                  <HelpTooltip
                                    {...ui.props({
                                      content: $.t('admin.ops.tooltips.jobs'),
                                    })}
                                  />
                                ) : null}
                              </div>
                            }
                            {!$.props.fullscreen ? (
                              <LiquidButton
                                {...ui.props({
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
                            className="views-admin-ops-components-ops-dashboard-header__panel-53"
                          >
                            {ui.text($.t('common.total'))}{' '}
                            {
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.jobHeartbeats.length)}
                              </span>
                            }
                            {' · '}
                            {ui.text($.t('common.warning'))}{' '}
                            {
                              <span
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
              show: $.showJobsDetails,
              title: $.t('admin.ops.jobs'),
              width: 'wide',
              onClose: () => {
                $.showJobsDetails = false
              },
            })}
          >
            {!$.jobHeartbeats.length ? (
              <div className="views-admin-ops-components-ops-dashboard-header__panel-55">
                {ui.text($.t('admin.ops.noData'))}
              </div>
            ) : (
              <div className="views-admin-ops-components-ops-dashboard-header__panel-10">
                {ui.list($.jobHeartbeats, (hb) => (
                  <div
                    key={hb.job_name}
                    className="views-admin-ops-components-ops-dashboard-header__panel-56"
                  >
                    {
                      <div
                        className="views-admin-ops-components-ops-dashboard-header__panel-57"
                      >
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-58"
                          >
                            {ui.text(hb.job_name)}
                          </div>
                        }
                        {
                          <div
                            className="views-admin-ops-components-ops-dashboard-header__panel-59"
                          >
                            {hb.last_duration_ms != null ? (
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text(hb.last_duration_ms)}
                                {'ms'}
                              </span>
                            ) : null}
                            {<span>{ui.text($.formatTimeShort(hb.updated_at))}</span>}
                          </div>
                        }
                      </div>
                    }
                    {
                      <div
                        className="views-admin-ops-components-ops-dashboard-header__panel-60"
                      >
                        {
                          <div>
                            {ui.text($.t('admin.ops.lastSuccess'))}{' '}
                            {
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.formatTimeShort(hb.last_success_at))}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div>
                            {ui.text($.t('admin.ops.lastError'))}{' '}
                            {
                              <span
                                className="views-admin-ops-components-ops-dashboard-header__text-16"
                              >
                                {ui.text($.formatTimeShort(hb.last_error_at))}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div>
                            {ui.text($.t('admin.ops.result'))}{' '}
                            {
                              <span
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
      </div>
    )
  },
)
