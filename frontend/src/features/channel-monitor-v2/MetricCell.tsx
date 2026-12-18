import { computed } from '@/ui/state'
import type { HealthState } from '@/api/channelMonitorV2'

import * as ui from '@/ui/view'

export default ui.view('MetricCell', ['label', 'value', 'detail', 'state', 'title'], [], [], (ctx) => {
  const props = ctx.inputs<{
    label: string
    value: string
    detail: string
    state?: HealthState
    /** Exact numeric tooltip (e.g. uncompacted RPM/TPM). */
    title?: string
  }>()

  /** Split "AVG 475ms · P90 800ms" into chips so nothing is ellipsized. */
  const detailParts = computed(() => {
    const raw = (props.detail || '').trim()
    if (!raw || raw === '-') return []
    return raw
      .split(/\s*[·|]\s*/)
      .map((part) => part.trim())
      .filter(Boolean)
  })

  const missingValue = computed(() => {
    const value = (props.value || '').trim()
    return value === '' || value === '-' || value === '—'
  })

  const resolvedState = computed(() => (missingValue.value ? undefined : props.state))

  const stateClass = computed(() => {
    if (!resolvedState.value) {
      return missingValue.value
        ? 'features-channel-monitor-v2-metric-cell__state-5'
        : 'features-channel-monitor-v2-metric-cell__state'
    }
    if (resolvedState.value === 'healthy') return 'features-channel-monitor-v2-metric-cell__state-2'
    if (resolvedState.value === 'warning') return 'features-channel-monitor-v2-metric-cell__state-3'
    if (resolvedState.value === 'critical') return 'features-channel-monitor-v2-metric-cell__state-4'
    return 'features-channel-monitor-v2-metric-cell__state-5'
  })

  const dotClass = computed(() => {
    if (resolvedState.value === 'healthy') return 'status-fill--success'
    if (resolvedState.value === 'warning') return 'status-fill--warning'
    if (resolvedState.value === 'critical') return 'status-fill--danger'
    return 'features-channel-monitor-v2-metric-cell__state-6'
  })

  const $ = ui.bindings({ dotClass, resolvedState, stateClass, detailParts })
  return () => (
    <div
      {...ui.dom({
        className: 'features-channel-monitor-v2-metric-cell__panel stat-card monitor-glass-card',
        title: ctx.props.title || undefined,
      })}
    >
      {$.resolvedState ? (
        <div
          {...ui.dom({
            className: ['features-channel-monitor-v2-metric-cell__panel-2', $.dotClass],
            'aria-hidden': 'true',
          })}
        />
      ) : null}
      {
        <div className="features-channel-monitor-v2-metric-cell__panel-3">
          {
            <span className="features-channel-monitor-v2-metric-cell__text stat-label">
              {ui.text(ctx.props.label)}
            </span>
          }
          {
            <strong
              {...ui.dom({
                className: ['features-channel-monitor-v2-metric-cell__strong stat-value', $.stateClass],
              })}
            >
              {ui.text(ctx.props.value)}
            </strong>
          }
          {$.detailParts.length > 1 ? (
            <div className="features-channel-monitor-v2-metric-cell__panel-4">
              {ui.list($.detailParts, (part, index) => (
                <span key={`${index}:${part}`} className="features-channel-monitor-v2-metric-cell__text-2">
                  {ui.text(part)}
                </span>
              ))}
            </div>
          ) : ctx.props.detail ? (
            <small className="features-channel-monitor-v2-metric-cell__small">
              {ui.text(ctx.props.detail)}
            </small>
          ) : null}
        </div>
      }
    </div>
  )
})
