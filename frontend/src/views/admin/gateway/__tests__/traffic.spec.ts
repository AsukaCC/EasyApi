import { act, cleanup, renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { filterQuery, forTrafficSettings, forTrafficTab, readTrafficQuery, snapshotParams, type TrafficTab } from '../traffic'
import { fetchSnapshot, useSample, useTraffic } from '../useTraffic'

const api = vi.hoisted(() => ({
  getDashboardSnapshotV2: vi.fn(), getAdvancedSettings: vi.fn(), getDashboardOverview: vi.fn(),
  getThroughputTrend: vi.fn(), getErrorTrend: vi.fn(),
}))
const realtime = vi.hoisted(() => vi.fn())
vi.mock('@/api/admin/dashboard', () => ({ getRealtimeMetrics: realtime }))
vi.mock('@/api/admin/ops', () => ({ opsAPI: api }))

describe('traffic links', () => {
  it('opens a linked rule or upstream error and retains only shared filters when switching tabs', () => {
    const shared = { tr: '1h', group_id: 'g1', platform: 'openai', mode: 'raw', fullscreen: '1' }
    const query = { ...shared, open_error_details: '1', error_type: 'upstream' }
    const { selected, errorType, fullscreen, filters } = readTrafficQuery(query, 'auto')
    expect({ selected, errorType, fullscreen }).toEqual({ selected: 'analysis', errorType: 'upstream', fullscreen: true })
    expect(snapshotParams(filters)).toEqual({ time_range: '1h', group_id: 'g1', platform: 'openai', mode: 'raw' })
    const rule = { ...shared, open_alert_rules: 'true', alert_rule_id: 'rule' }
    expect(readTrafficQuery(rule, 'auto')).toMatchObject({ selected: 'alerts', rule: 'rule' })
    expect(forTrafficTab(rule, 'overview')).toEqual(shared)
    expect(forTrafficSettings(rule, 'alerts')).toEqual({ ...shared, tab: 'alerts', settings: '1' })
    expect(forTrafficSettings({ ...shared, tab: 'analysis', view: 'errors' }, 'analysis')).toEqual({
      ...shared, tab: 'analysis', view: 'errors', settings: '1',
    })
    expect(forTrafficTab(query, 'runtime')).toEqual({ ...shared, tab: 'runtime' })
    expect(readTrafficQuery({ tab: 'settings', fullscreen: '1' }, 'auto')).toMatchObject({
      configure: true, selected: 'overview', fullscreen: false,
    })
    expect(readTrafficQuery({ tab: 'runtime', settings: '1' }, 'auto')).toMatchObject({
      configure: true, selected: 'runtime',
    })
    expect(forTrafficTab({ ...shared, settings: '1' }, 'alerts')).not.toHaveProperty('settings')
  })

  it('converts custom times to UTC and removes the old bounds for relative ranges', () => {
    const query = { tr: 'custom', start_time: '2026-01-15T08:00:00+08:00', end_time: '2026-01-15T09:00:00+08:00' }
    const { filters } = readTrafficQuery(query, 'preagg')
    const params = snapshotParams(filters)
    expect(params).toMatchObject({
      start_time: '2026-01-15T00:00:00.000Z', end_time: '2026-01-15T01:00:00.000Z', mode: 'preagg',
    })
    expect(params).not.toHaveProperty('time_range')
    expect(filterQuery(query, { ...filters, timeRange: '5m' })).toEqual({ tr: '5m', mode: 'preagg' })
  })

  it('falls back safely on invalid, backwards or unsupported filters', () => {
    const { filters, selected } = readTrafficQuery({ tr: 'custom', start_time: '2026-01-02', end_time: '2026-01-01',
      mode: 'unsupported', platform: 'other', tab: 'missing' }, 'invalid')
    expect(selected).toBe('overview')
    expect(snapshotParams(filters)).toEqual({ time_range: '30m', mode: 'auto' })
  })
})

describe('traffic data', () => {
  const { filters } = readTrafficQuery({}, 'auto')
  const params = snapshotParams(filters)

  beforeEach(() => {
    vi.resetAllMocks()
    api.getDashboardSnapshotV2.mockResolvedValue({ overview: {} })
    api.getAdvancedSettings.mockResolvedValue({ auto_refresh_enabled: false })
    realtime.mockResolvedValue({ active_requests: 1 })
  })
  afterEach(() => {
    cleanup()
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('keeps one snapshot across analysis and runtime, without polling it on logs or billing', async () => {
    const { result, rerender } = renderHook((tab: TrafficTab) => useTraffic(tab, filters, true, true),
      { initialProps: 'overview' as TrafficTab })
    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(api.getAdvancedSettings).not.toHaveBeenCalled()
    expect(result.current.seconds).toBe(15)
    rerender('analysis')
    await waitFor(() => expect(result.current.config).toBeDefined())
    rerender('runtime')
    expect(result.current.snapshot.value).toBeDefined()
    expect(result.current.seconds).toBe(0)
    rerender('logs')
    expect(result.current.snapshot.value).toBeUndefined()
    rerender('billing')
    expect(api.getDashboardSnapshotV2).toHaveBeenCalledTimes(1)
    expect(api.getAdvancedSettings).toHaveBeenCalledTimes(1)
    expect(realtime).toHaveBeenCalledTimes(1)
  })

  it('uses the current time range and group for each snapshot and manual refresh', async () => {
    const { result, rerender } = renderHook((current: typeof filters) => useTraffic('analysis', current, true, true),
      { initialProps: filters })
    await waitFor(() => expect(result.current.loading).toBe(false))
    rerender({ ...filters, timeRange: '5m', groupId: 'one' })
    expect(api.getDashboardSnapshotV2).toHaveBeenLastCalledWith(
      expect.objectContaining({ time_range: '5m', group_id: 'one' }), expect.anything())
    rerender({ ...filters, timeRange: '6h', groupId: 'two' })
    await waitFor(() => expect(result.current.loading).toBe(false))
    await act(async () => result.current.refresh())
    expect(api.getDashboardSnapshotV2.mock.calls.map(([query]) => [query.time_range, query.group_id])).toEqual([
      ['30m', undefined], ['5m', 'one'], ['6h', 'two'], ['6h', 'two'],
    ])
  })

  it('keeps realtime available without historical monitoring', async () => {
    const { result } = renderHook(() => useTraffic('overview', filters, false, true))
    await waitFor(() => expect(result.current.live.value?.active_requests).toBe(1))
    expect(api.getDashboardSnapshotV2).not.toHaveBeenCalled()
    expect(api.getAdvancedSettings).not.toHaveBeenCalled()
  })

  it('waits for settings and does not make hidden tab refresh calls', async () => {
    vi.useFakeTimers()
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true)
    const { rerender } = renderHook((ready: boolean) => useTraffic('overview', filters, true, ready), { initialProps: false })
    await act(async () => {})
    expect(api.getDashboardSnapshotV2).not.toHaveBeenCalled()
    await act(async () => rerender(true))
    await act(async () => vi.advanceTimersByTimeAsync(30000))
    expect(realtime).toHaveBeenCalledTimes(1)
    hidden.mockReturnValue(false)
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')) })
    expect(api.getDashboardSnapshotV2).toHaveBeenCalledTimes(2)
    expect(realtime).toHaveBeenCalledTimes(2)
  })

  it('cancels obsolete requests and only keeps old data on a same-filter failure', async () => {
    let finish!: (data: string) => void
    const first = new Promise<string>(resolve => { finish = resolve })
    const request = vi.fn().mockReturnValueOnce(first).mockResolvedValueOnce('group B').mockRejectedValueOnce(new Error())
    const { result, rerender } = renderHook(({ key, revision }) => useSample<string>(key, revision, request),
      { initialProps: { key: 'a', revision: 0 } })
    rerender({ key: 'b', revision: 0 })
    expect(request.mock.calls[0][0].aborted).toBe(true)
    await waitFor(() => expect(result.current.value).toBe('group B'))
    await act(async () => finish('group A'))
    expect(result.current.value).toBe('group B')
    rerender({ key: 'b', revision: 1 })
    await waitFor(() => expect(result.current.failed).toBe(true))
    expect(result.current.value).toBe('group B')
    request.mockReturnValueOnce(new Promise(() => {}))
    rerender({ key: 'c', revision: 1 })
    expect(result.current.value).toBeUndefined()
  })

  it.each([{ status: 404, code: 'OPS_DISABLED' }, { status: 403 }, { status: 503 }])(
    'does not retry separate endpoints on a disabled, forbidden or failed snapshot %o', async error => {
      api.getDashboardSnapshotV2.mockRejectedValueOnce(error)
      await expect(fetchSnapshot(params, new AbortController().signal)).rejects.toBe(error)
      expect(api.getDashboardOverview).not.toHaveBeenCalled()
      expect(api.getThroughputTrend).not.toHaveBeenCalled()
      expect(api.getErrorTrend).not.toHaveBeenCalled()
    },
  )

  it('uses the three legacy endpoints only when snapshots are not supported', async () => {
    const { signal } = new AbortController()
    api.getDashboardSnapshotV2.mockRejectedValueOnce({ status: 404 })
    api.getDashboardOverview.mockResolvedValue({ request_count_total: 8 })
    api.getThroughputTrend.mockResolvedValue({ points: [] })
    api.getErrorTrend.mockResolvedValue({ points: [] })
    expect(await fetchSnapshot(params, signal)).toMatchObject({ overview: { request_count_total: 8 } })
    for (const fn of [api.getDashboardOverview, api.getThroughputTrend, api.getErrorTrend]) {
      expect(fn).toHaveBeenCalledWith(params, { signal })
    }
  })
})
