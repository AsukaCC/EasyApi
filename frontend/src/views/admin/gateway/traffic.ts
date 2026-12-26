import type { LocationQuery } from '@/router/navigation'
import type { OpsQueryMode, getDashboardSnapshotV2 } from '@/api/admin/ops'

export const trafficTabs = ['overview', 'analysis', 'billing', 'runtime', 'alerts', 'logs'] as const
export const ranges = ['5m', '30m', '1h', '6h', '24h'] as const
export const queryModes = ['auto', 'raw', 'preagg'] as const
export type TrafficTab = typeof trafficTabs[number]
export type TimeRange = typeof ranges[number] | 'custom'
export type Filters = {
  timeRange: TimeRange
  start?: string
  end?: string
  platform: string
  groupId: string
  mode: OpsQueryMode
}
export type SnapshotParams = Parameters<typeof getDashboardSnapshotV2>[0]

export function read(query: LocationQuery, key: string) {
  const value = query[key]
  return (Array.isArray(value) ? value[0] : value)?.trim() ?? ''
}

function flag(query: LocationQuery, key: string) {
  const value = read(query, key)
  return value === '1' || value === 'true'
}

export function validPeriod(start: string, end: string) {
  return Number.isFinite(Date.parse(start)) && Number.isFinite(Date.parse(end)) && Date.parse(start) < Date.parse(end)
}

export function readTrafficQuery(query: LocationQuery, defaultMode: string) {
  const tab = read(query, 'tab')
  const rule = read(query, 'alert_rule_id')
  const errors = flag(query, 'open_error_details')
  const selected: TrafficTab = rule || flag(query, 'open_alert_rules') ? 'alerts'
    : errors ? 'analysis' : trafficTabs.find(t => t === tab) ?? 'overview'
  const tr = read(query, 'tr')
  const start = read(query, 'start_time')
  const end = read(query, 'end_time')
  const custom = tr === 'custom' && validPeriod(start, end)
  const mode = read(query, 'mode')
  const filters: Filters = {
    timeRange: custom ? 'custom' : ranges.find(v => v === tr) ?? '30m',
    start: custom ? new Date(start).toISOString() : undefined,
    end: custom ? new Date(end).toISOString() : undefined,
    platform: read(query, 'platform') === 'openai' ? 'openai' : '',
    groupId: read(query, 'group_id'),
    mode: queryModes.find(v => v === mode) ?? queryModes.find(v => v === defaultMode) ?? 'auto',
  }
  return {
    selected, filters, rule, fullscreen: tab !== 'settings' && flag(query, 'fullscreen'),
    configure: (tab === 'settings' || flag(query, 'settings')) && !rule && !errors && !flag(query, 'open_alert_rules'),
    errorType: errors ? (read(query, 'error_type') === 'upstream' ? 'upstream' : 'request') : undefined,
  } as const
}

export function snapshotParams(filters: Filters): SnapshotParams {
  return {
    ...(filters.timeRange === 'custom'
      ? { start_time: filters.start, end_time: filters.end }
      : { time_range: filters.timeRange }),
    platform: filters.platform || undefined,
    group_id: filters.groupId || undefined,
    mode: filters.mode,
  }
}

// An open dialog belongs to its originating link, not to the next tab.
export function forTrafficTab(query: LocationQuery, tab: TrafficTab): LocationQuery {
  const next = { ...query }
  delete next.view
  if (tab !== 'analysis' && tab !== 'billing') {
    for (const key of recordKeys) delete next[key]
  } else {
    for (const key of ['error_phase', 'error_category', 'status_code']) delete next[key]
    if (tab === 'billing') {
      delete next.request_id
      delete next.upstream_model_mismatch
    }
  }
  for (const key of ['open_alert_rules', 'alert_rule_id', 'open_error_details', 'error_type']) delete next[key]
  if (tab === 'overview') delete next.tab
  else next.tab = tab
  delete next.settings
  return next
}

export function forTrafficSettings(query: LocationQuery, tab: TrafficTab): LocationQuery {
  const next = { ...query, settings: '1' } as LocationQuery
  // A rule deep link selects Alerts even without an explicit tab.
  if (read(query, 'alert_rule_id') || flag(query, 'open_alert_rules')) next.tab = tab
  for (const key of ['open_alert_rules', 'alert_rule_id', 'open_error_details', 'error_type']) delete next[key]
  return next
}

export function filterQuery(query: LocationQuery, filters: Filters): LocationQuery {
  const next = { ...query, mode: filters.mode } as LocationQuery
  for (const key of ['tr', 'start_time', 'end_time', 'platform', 'group_id']) delete next[key]
  if (filters.platform) next.platform = filters.platform
  if (filters.groupId) next.group_id = filters.groupId
  if (filters.timeRange !== '30m') next.tr = filters.timeRange
  if (filters.timeRange === 'custom') {
    next.start_time = filters.start ?? null
    next.end_time = filters.end ?? null
  }
  return next
}

export const recordKeys = ['scope', 'start_date', 'end_date', 'user_id', 'api_key_id', 'account_id',
  'model', 'request_type', 'request_id', 'native_compaction_v2', 'billing_type', 'billing_mode',
  'upstream_model_mismatch', 'error_phase', 'error_category', 'status_code'] as const

export type RecordView = 'records' | 'errors' | 'summary' | 'ranking'
export type Section = RecordView | 'performance'

export function trafficSections(tab: TrafficTab, inspect: boolean): Section[] {
  if (tab === 'analysis') return inspect ? ['records', 'errors', 'performance'] : ['records']
  return tab === 'billing' ? ['summary', 'ranking'] : []
}

export function trafficAccess(query: LocationQuery, requested: TrafficTab, simple: boolean, ops: boolean) {
  const inspect = !simple && ops
  const tabs = trafficTabs.filter(tab => inspect || tab === 'overview' || tab === 'analysis' ||
    tab === 'billing')
  const tab = tabs.includes(requested) ? requested : 'overview'
  const sections = trafficSections(tab, inspect)
  const selected = flag(query, 'open_error_details') ? 'performance' : read(query, 'view')
  const section = sections.find(key => selected === key) ?? sections.at(0)
  const records = section === 'performance' ? undefined : section
  return { tab, tabs, section, sections, records, inspect }
}

export function forTrafficSection(query: LocationQuery, tab: TrafficTab, section: Section) {
  const next = forTrafficTab(query, tab)
  next.view = section
  if (section === 'errors') {
    for (const key of ['error_phase', 'error_category', 'status_code']) {
      if (key in query) next[key] = query[key]
    }
  }
  if (section !== 'records') delete next.request_id
  return next
}
