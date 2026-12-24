import type { AdminUsageQueryParams, AdminUsageRoleScope } from '@/api/admin/usage'
import type { LocationQuery } from '@/router/navigation'
import type { UsageRequestType } from '@/types'
import { requestTypeToLegacyStream } from '@/utils/usageRequestType'
import { formatDateValue } from '@/utils/datetime'
import { read, recordKeys, type RecordView } from './traffic'

const types: UsageRequestType[] = ['sync', 'stream', 'ws_v2', 'test', 'live', 'cyber']

// A numbered pager and the export both need the full count. Without exact_total
// the API returns only the current offset, this page and a possible next row.
export function recordPage(filters: AdminUsageQueryParams, page: number, pageSize: number): AdminUsageQueryParams {
  const stream = filters.request_type ? requestTypeToLegacyStream(filters.request_type) : filters.stream
  return { ...filters, stream: stream ?? undefined, page, page_size: pageSize, exact_total: true }
}

export function defaultDates(now = new Date()) {
  const start = new Date(now.getTime() - 24 * 60 * 60 * 1000)
  return { start: formatDateValue(start, 'YYYY-MM-DD'), end: formatDateValue(now, 'YYYY-MM-DD') }
}

function date(s: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(s) || !Number.isFinite(Date.parse(s))) return
  return new Date(s).toISOString().startsWith(s) ? s : undefined
}

function optionalFlag(value: string) {
  if (value === 'true' || value === '1') return true
  if (value === 'false' || value === '0') return false
}

export function readRecordFilters(query: LocationQuery, section: RecordView) {
  const value = (key: string) => read(query, key) || undefined
  const scope = value('scope')
  const role: AdminUsageRoleScope = scope === 'regular' || scope === 'admin' || (scope === 'system' && section !== 'errors' && section !== 'ranking') ? scope : 'all'
  const dates = defaultDates()
  const from = date(read(query, 'start_date'))
  const to = date(read(query, 'end_date'))
  const common: AdminUsageQueryParams = {
    start_date: from || dates.start,
    end_date: to || dates.end,
    group_id: value('group_id'), account_id: value('account_id'), model: value('model'),
    user_id: role === 'system' ? undefined : value('user_id'),
    api_key_id: role === 'system' ? undefined : value('api_key_id'),
  }
  if (common.start_date! > common.end_date!) {
    common.start_date = dates.start
    common.end_date = dates.end
  }
  if (section === 'errors') {
    const status = read(query, 'status_code')
    return { role, filters: { ...common, error_category: value('error_category'),
      error_phase: value('error_phase'), status_code: /^[1-5]\d{2}$/.test(status) ? Number(status) : null } }
  }
  const system = role === 'system'
  const billingType = system ? '' : read(query, 'billing_type')
  const filters: AdminUsageQueryParams = {
    ...common, request_type: system ? 'test' : types.find(type => type === value('request_type')),
    native_compaction_v2: system ? null : optionalFlag(read(query, 'native_compaction_v2')) ?? null,
    billing_type: /^\d+$/.test(billingType) ? Number(billingType) : null,
    billing_mode: system ? undefined : value('billing_mode'),
    ...(section === 'records' ? { request_id: value('request_id'),
      upstream_model_mismatch: optionalFlag(read(query, 'upstream_model_mismatch')) } : {}),
  }
  return { role, filters }
}

export function recordQuery(query: LocationQuery, filters: AdminUsageQueryParams, scope: AdminUsageRoleScope) {
  const next = { ...query, scope } as LocationQuery
  for (const key of [...recordKeys, 'group_id'] as const) {
    if (key === 'scope') continue
    const value = filters[key]
    if (value === undefined || value === null || value === '') delete next[key]
    else next[key] = String(value)
  }
  return next
}
