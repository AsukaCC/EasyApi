import { describe, it, expect } from 'vitest'
import { buildApiKeyGroupFilterOptions } from '../apiKeyGroupFilterOptions'
import type { AdminGroup } from '@/types'

const labels = {
  all: 'All',
  exclusive: 'Exclusive',
  public: 'Public',
  disabled: 'Disabled',
}

const exclusiveId = '10000000-0000-4000-8000-000000000001'
const publicId = '10000000-0000-4000-8000-000000000002'
const subscriptionId = '10000000-0000-4000-8000-000000000003'
const disabledId = '10000000-0000-4000-8000-000000000004'

function g(partial: Partial<AdminGroup>): AdminGroup {
  return {
    id: exclusiveId,
    name: '',
    status: 'active',
    is_exclusive: false,
    subscription_type: 'standard',
    ...partial,
  } as AdminGroup
}

describe('buildApiKeyGroupFilterOptions', () => {
  it('keeps retired subscription groups filterable under Disabled after active groups', () => {
    const groups = [
      g({ id: exclusiveId, name: 'Excl', is_exclusive: true, subscription_type: 'standard' }),
      g({ id: publicId, name: 'Pub', is_exclusive: false, subscription_type: 'standard' }),
      g({ id: subscriptionId, name: 'Sub', is_exclusive: false, subscription_type: 'subscription' }),
    ]
    expect(buildApiKeyGroupFilterOptions(groups, labels)).toEqual([
      { value: null, label: 'All' },
      { value: '__group_section_exclusive__', label: 'Exclusive', kind: 'group', disabled: true },
      { value: exclusiveId, label: 'Excl' },
      { value: '__group_section_public__', label: 'Public', kind: 'group', disabled: true },
      { value: publicId, label: 'Pub' },
      { value: '__group_section_disabled__', label: 'Disabled', kind: 'group', disabled: true },
      { value: subscriptionId, label: 'Sub' },
    ])
  })

  it('keeps an exclusive legacy subscription out of the active exclusive section', () => {
    const groups = [g({ id: subscriptionId, name: 'X', is_exclusive: true, subscription_type: 'subscription' })]
    const opts = buildApiKeyGroupFilterOptions(groups, labels)
    expect(opts).toContainEqual({ value: subscriptionId, label: 'X' })
    expect(opts.map(o => o.label)).toEqual(['All', 'Disabled', 'X'])
    expect(opts.find((o) => o.label === 'Exclusive')).toBeUndefined()
  })

  it('skips empty section headers', () => {
    const groups = [g({ id: publicId, name: 'Pub', is_exclusive: false, subscription_type: 'standard' })]
    const opts = buildApiKeyGroupFilterOptions(groups, labels)
    expect(opts.find((o) => o.label === 'Exclusive')).toBeUndefined()
    expect(opts.find((o) => o.label === 'Disabled')).toBeUndefined()
    expect(opts).toContainEqual({ value: '__group_section_public__', label: 'Public', kind: 'group', disabled: true })
  })

  it('places non-active groups in a separate disabled section (not omitted)', () => {
    const groups = [
      g({ id: exclusiveId, name: 'Active', is_exclusive: true }),
      g({ id: publicId, name: 'Inactive', is_exclusive: true, status: 'inactive' }),
    ]
    const opts = buildApiKeyGroupFilterOptions(groups, labels)
    // Active exclusive group appears in Exclusive section
    expect(opts).toContainEqual({ value: exclusiveId, label: 'Active' })
    // Disabled group appears in Disabled section
    expect(opts).toContainEqual({ value: publicId, label: 'Inactive' })
    // Disabled section header present
    expect(opts).toContainEqual({ value: '__group_section_disabled__', label: 'Disabled', kind: 'group', disabled: true })
    expect(opts.map((o) => o.label)).toEqual(['All', 'Exclusive', 'Active', 'Disabled', 'Inactive'])
  })

  it('section headers have unique keys distinct from group UUIDs and the all option', () => {
    const groups = [
      g({ id: exclusiveId, name: 'E', is_exclusive: true }),
      g({ id: publicId, name: 'P', is_exclusive: false }),
      g({ id: subscriptionId, name: 'S', subscription_type: 'subscription' }),
      g({ id: disabledId, name: 'D', status: 'inactive' }),
    ]
    const opts = buildApiKeyGroupFilterOptions(groups, labels)
    expect(opts.filter(o => o.kind === 'group').map(o => o.label)).toEqual(['Exclusive', 'Public', 'Disabled'])
    expect(opts.slice(-2).map(o => o.value)).toEqual([subscriptionId, disabledId])
    expect(new Set(opts.map((o) => o.value)).size).toBe(opts.length)
  })

  it('returns only the all-option when there are no groups', () => {
    expect(buildApiKeyGroupFilterOptions([], labels)).toEqual([{ value: null, label: 'All' }])
  })
})
