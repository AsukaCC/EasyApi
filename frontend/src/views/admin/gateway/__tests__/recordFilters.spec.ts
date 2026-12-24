import { describe, expect, it } from 'vitest'
import { forTrafficSection, forTrafficTab, readTrafficQuery, trafficAccess } from '../traffic'
import { readRecordFilters, recordPage, recordQuery } from '../recordFilters'
import { requestRecordQuery } from '@/router/gateway'

describe('gateway records navigation', () => {
  it('isolates diagnostics from stale user, billing and key filters', () => {
    const direct = { ...requestRecordQuery('system'), account_id: 'target', user_id: 'owner', api_key_id: 'key',
      billing_type: '0', billing_mode: 'token', request_type: 'sync', native_compaction_v2: 'true' }
    for (const section of ['records', 'summary'] as const) {
      const { role, filters } = readRecordFilters(direct, section)
      expect(role).toBe('system')
      const query = recordQuery(direct, filters, role)
      expect(query).toMatchObject({ account_id: 'target', request_type: 'test', scope: 'system' })
      for (const field of ['user_id', 'api_key_id', 'billing_mode', 'billing_type', 'native_compaction_v2']) {
        expect(query).not.toHaveProperty(field)
      }
      expect(recordPage(filters, 1, 10).stream).toBeUndefined()
    }
    expect(readRecordFilters(direct, 'errors').role).toBe('all')
    expect(readRecordFilters(direct, 'ranking').role).toBe('all')
  })

  it('uses an exact count for the table and export without overriding scope or mutating filters', () => {
    const filters = { scope: 'regular' as const, group_id: 'demo', stream: false, sort_order: 'asc' as const }
    for (const [page, size] of [[2, 20], [1, 100]]) {
      expect(recordPage(filters, page, size)).toEqual({ ...filters, page, page_size: size, exact_total: true })
    }
    expect(filters).not.toHaveProperty('exact_total')
  })

  it('opens filtered records by default or the exact diagnostic view for error deep links', () => {
    expect(trafficAccess({}, 'analysis', false, true)).toMatchObject({
      records: 'records', sections: ['records', 'errors', 'performance'],
    })
    const link = { ...requestRecordQuery(), open_error_details: '1', error_type: 'upstream' }
    const result = readTrafficQuery(link, 'auto')
    expect(result.errorType).toEqual('upstream')
    expect(trafficAccess(link, result.selected, false, true)).toMatchObject({
      section: 'performance', records: undefined,
    })
    expect(forTrafficSection(link, 'analysis', 'performance')).not.toHaveProperty('open_error_details')
  })

  it.each([[true, true], [true, false], [false, false]])('keeps records without operational access (%s, %s)', (simple, enabled) => {
    const result = trafficAccess({ view: 'errors' }, 'analysis', simple, enabled)
    expect(result.tabs).toEqual(simple ? ['overview', 'analysis', 'billing'] : ['overview', 'analysis', 'billing', 'settings'])
    expect(result.records).toBe('records')
    expect(result.inspect).toBe(false)
    expect(trafficAccess({ view: 'ranking' }, 'billing', simple, enabled).records).toBe('ranking')
  })

  it('keeps role, IDs, dates, false and zero filters through a link round trip', () => {
    const raw = { ...requestRecordQuery('admin'), request_type: 'test', start_date: '2026-07-01',
      end_date: '2026-07-02', user_id: 'user', group_id: 'group', account_id: 'account', api_key_id: 'key',
      billing_type: '0', upstream_model_mismatch: 'false', native_compaction_v2: 'false', request_id: 'req' }
    const { role, filters } = readRecordFilters(raw, 'records')
    expect(role).toBe('admin')
    expect(filters).toMatchObject({ request_type: 'test', native_compaction_v2: false,
      billing_type: 0, upstream_model_mismatch: false })
    expect(recordQuery(requestRecordQuery(), filters, role)).toEqual(raw)
    expect(forTrafficTab(raw, 'overview')).toEqual({ group_id: 'group' })
    const billing = forTrafficTab(raw, 'billing')
    expect(billing).toMatchObject({ group_id: 'group', user_id: 'user', scope: 'admin' })
    expect(billing).not.toHaveProperty('request_id')
    expect(billing).not.toHaveProperty('upstream_model_mismatch')
  })

  it('keeps error-only and billing-only filters separated', () => {
    const query = { ...requestRecordQuery('regular'), request_type: 'stream', billing_type: '1',
      status_code: '429', error_category: 'client', request_id: 'req', user_id: 'user' }
    const errors = readRecordFilters(query, 'errors')
    expect(errors.filters).toMatchObject({ status_code: 429, error_category: 'client', user_id: 'user' })
    expect(errors.filters).not.toHaveProperty('billing_type')
    expect(errors.filters).not.toHaveProperty('request_id')
    expect(readRecordFilters(query, 'records').filters).not.toHaveProperty('status_code')
    expect(forTrafficSection(query, 'analysis', 'records')).not.toHaveProperty('error_category')
  })
})
