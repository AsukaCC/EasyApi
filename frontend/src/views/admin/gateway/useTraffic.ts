import { useEffect, useState } from 'react'
import { getRealtimeMetrics } from '@/api/admin/dashboard'
import { opsAPI, type OpsDashboardSnapshotV2Response } from '@/api/admin/ops'
import { snapshotParams, type Filters, type SnapshotParams, type TrafficTab } from './traffic'

type Sample<T> = {
  key: string | null
  pending: boolean
  value?: T
  sampledAt?: number
  failed?: boolean
  disabled?: boolean
}

function isDisabled(error: unknown) {
  return typeof error === 'object' && error !== null && 'code' in error && error.code === 'OPS_DISABLED'
}

// A refresh may retain the last good sample for the same filters, never for another group.
export function useSample<T>(key: string | null, revision: number, request: (signal: AbortSignal) => Promise<T>) {
  const [sample, setSample] = useState<Sample<T>>({ key: null, pending: false })
  // The key includes every query parameter. Run the request from this render
  // so a new key cannot be paired with an earlier filter closure.
  useEffect(() => {
    if (key === null) {
      setSample({ key: null, pending: false })
      return
    }
    const controller = new AbortController()
    const signal = controller.signal
    setSample(old => ({ ...(old.key === key && !old.disabled ? old : {}), key, pending: true }))
    void request(signal).then(value => {
      if (!signal.aborted) setSample({ key, pending: false, value, sampledAt: Date.now() })
    }).catch(error => {
      if (signal.aborted) return
      if (isDisabled(error)) setSample({ key, pending: false, disabled: true })
      else setSample(old => ({ ...old, pending: false, failed: true }))
    })
    return () => controller.abort()
  }, [key, revision])
  return sample.key === key ? sample : { key, pending: key !== null } as Sample<T>
}

export async function fetchSnapshot(params: SnapshotParams, signal: AbortSignal): Promise<OpsDashboardSnapshotV2Response> {
  try {
    return await opsAPI.getDashboardSnapshotV2(params, { signal })
  } catch (error) {
    // Only servers without snapshot support need the older, separate endpoints.
    const status = (error as { status?: number })?.status
    if (signal.aborted || isDisabled(error) || ![404, 405, 501].includes(status ?? 0)) throw error
    const [overview, throughput_trend, error_trend] = await Promise.all([
      opsAPI.getDashboardOverview(params, { signal }),
      opsAPI.getThroughputTrend(params, { signal }),
      opsAPI.getErrorTrend(params, { signal }),
    ])
    return { generated_at: new Date().toISOString(), overview, throughput_trend, error_trend }
  }
}

export function useTraffic(tab: TrafficTab, filters: Filters, enabled: boolean, ready: boolean) {
  const [revision, setRevision] = useState(0)
  const [settingsRevision, setSettingsRevision] = useState(0)
  const history = tab === 'overview' || tab === 'analysis' || tab === 'runtime'
  const params = snapshotParams(filters)
  const live = useSample(tab === 'overview' ? 'live' : null, revision, getRealtimeMetrics)
  const snapshot = useSample(ready && enabled && history ? JSON.stringify(params) : null,
    revision, signal => fetchSnapshot(params, signal))
  const options = useSample(ready && enabled && tab !== 'overview' && tab !== 'settings' && tab !== 'billing' ? 'advanced' : null,
    settingsRevision, signal => opsAPI.getAdvancedSettings({ signal }))
  const config = options.value
  const seconds = tab === 'overview' ? 15
    : config?.auto_refresh_enabled && (tab === 'analysis' || tab === 'runtime' || tab === 'logs')
      ? Math.max(5, config.auto_refresh_interval_seconds || 30) : 0
  const loading = live.pending || snapshot.pending
  const refresh = () => setRevision(n => n + 1)
  useEffect(() => {
    if (!seconds || loading) return
    const refreshWhenVisible = () => {
      if (!document.hidden) setRevision(n => n + 1)
    }
    const timer = window.setInterval(refreshWhenVisible, seconds * 1000)
    document.addEventListener('visibilitychange', refreshWhenVisible)
    return () => {
      window.clearInterval(timer)
      document.removeEventListener('visibilitychange', refreshWhenVisible)
    }
  }, [seconds, tab, loading])

  return {
    live, snapshot, config, revision, loading, seconds, refresh,
    optionsFailed: options.failed,
    reloadOptions: () => setSettingsRevision(n => n + 1),
  }
}
