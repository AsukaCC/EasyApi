import { describe, expect, it } from 'vitest'
import { activePath, adminSections, personalSections, type NavSection } from '../navigationItems'
import type { CustomMenuItem } from '@/types'
import { gatewayPaths } from '@/router/gateway'

const t = (name: string) => name
const personal = { simple: false, affiliate: true, channels: true, support: true, tickets: null, custom: [] }
const admin = { simple: false, payment: true, affiliate: true, unread: 4 }
const links = (sections: NavSection[]) => sections.flatMap(section =>
  section.items.flatMap(item => (item.children ?? [item]).map(leaf => leaf.path)))
const custom = (id: string, sort_order: number, visibility: 'admin' | 'user' = 'user'): CustomMenuItem => ({
  id, label: id, url: 'https://example.test', icon_svg: '', sort_order, visibility,
})

it.each([true, false])('puts each dashboard in its own first section (simple=%s)', simple => {
  const user = personalSections(t, { ...personal, simple })
  const management = adminSections(t, { ...admin, simple })
  expect(user[0]?.key).toBe('overview')
  expect(management[0]?.key).toBe('overview')
  expect(user[0]?.items.map(item => item.path)).toEqual(['/dashboard'])
  expect(management[0]?.items.map(item => item.path)).toEqual(['/admin/dashboard'])
  expect(user[1]?.key).toBe('workspace')
  expect(links(user.slice(1))).not.toContain('/dashboard')
  expect(links(management.slice(1))).not.toContain('/admin/dashboard')
})

it.each([true, false])('places profile in each main menu once (simple=%s)', simple => {
  const user = personalSections(t, { ...personal, simple })
  const management = adminSections(t, { ...admin, simple })
  for (const [sections, group] of [[user, 'workspace'], [management, 'system']] as const) {
    expect(links(sections).filter(path => path === '/profile')).toHaveLength(1)
    expect(sections.find(section => section.key === group)?.items.at(-1)?.path).toBe('/profile')
    expect(activePath(sections, '/profile')).toBe('/profile')
  }
})

describe('personal navigation', () => {
  it('keeps a single copy of each user destination and no management or retired entries', () => {
    const paths = links(personalSections(t, personal))
    expect(paths).toEqual(['/dashboard', '/keys', '/usage', '/profile', '/purchase', '/orders', '/redeem',
      '/tickets', '/available-channels', '/affiliate'])
    expect(paths).not.toContain('/subscriptions')
  })

  it.each([false, undefined])('keeps billing links when optional services are %s', value => {
    const sections = personalSections(t, { ...personal, affiliate: value, channels: value, support: false })
    expect(links(sections)).toEqual(['/dashboard', '/keys', '/usage', '/profile', '/purchase', '/orders', '/redeem'])
  })

  it.each([true, false])('keeps recharge and order history together in simple mode %s', simple => {
    const billing = personalSections(t, { ...personal, simple }).find(section => section.key === 'billing')
    expect(billing?.items.map(item => item.path)).toEqual(
      simple ? ['/purchase', '/orders'] : ['/purchase', '/orders', '/redeem'],
    )
  })

  it.each([
    [false, 0, false], [false, 1, true], [true, 0, true],
  ] as const)('uses feature_enabled=%s and total=%d to gate historical ticket access', (enabled, total, show) => {
    const sections = personalSections(t, {
      ...personal, support: false, tickets: { feature_enabled: enabled, total, unread: total },
    })
    const entry = sections.flatMap(section => section.items).find(item => item.path === '/tickets')
    expect(!!entry).toBe(show)
    if (show) expect(entry?.badge).toBe(total)
  })

  it('filters and sorts custom entries without changing the public settings array', () => {
    const entries = [custom('b', 2), custom('hidden', 0, 'admin'), custom('a', 1)]
    const sections = personalSections(t, { ...personal, simple: true, custom: entries })
    expect(links(sections)).toEqual(['/dashboard', '/keys', '/profile', '/purchase', '/orders', '/affiliate', '/custom/a', '/custom/b'])
    expect(sections.map(section => section.key)).toEqual(['overview', 'workspace', 'billing', 'services', 'custom'])
    expect(entries.map(item => item.id)).toEqual(['b', 'hidden', 'a'])
  })
})

describe('management navigation', () => {
  it('exposes the full gateway only in standard mode', () => {
    const all = links(adminSections(t, admin))
    const simple = links(adminSections(t, { ...admin, simple: true }))
    expect(all).toEqual(expect.arrayContaining(Object.values(gatewayPaths)))
    expect(new Set(all).size).toBe(all.length)
    expect(all).not.toContain('/admin/settings/features')
    expect(all).not.toContain('/admin/ops')
    expect(all).not.toContain('/admin/ops/settings')
    expect(all.filter(path => path === gatewayPaths.traffic)).toHaveLength(1)
    expect(simple).toContain(gatewayPaths.traffic)
    expect(simple).toEqual(expect.arrayContaining(['/keys', '/admin/settings', '/admin/tickets', gatewayPaths.policy]))
    for (const path of [gatewayPaths.models, '/admin/groups', '/admin/users', '/admin/orders', '/admin/ops']) {
      expect(simple).not.toContain(path)
    }
  })

  it('keeps the settings entry when a feature is disabled', () => {
    const sections = adminSections(t, { ...admin, payment: false, affiliate: false })
    const paths = links(sections)
    for (const path of ['/admin/orders', '/admin/affiliates']) {
      expect(paths).toContain(path + '/settings')
      expect(paths).not.toContain(path)
    }
    expect(paths).not.toContain('/admin/orders/dashboard')
    expect(paths).toContain('/admin/affiliates/invites')
    expect(paths).not.toContain('/admin/affiliates/rebates')
    expect(sections.flatMap(section => section.items).find(item => item.path === '/admin/tickets')?.badge).toBe(4)
  })

  it.each([gatewayPaths.policy, gatewayPaths.rules, gatewayPaths.models, '/admin/settings/access',
    '/admin/users/point-changes', '/admin/accounts/monitor', '/admin/orders/dashboard'])('selects only %s', path => {
    expect(activePath(adminSections(t, admin), path)).toBe(path)
  })

  it('identifies descendants without treating the gateway index as a wildcard', () => {
    const sections = adminSections(t, admin)
    expect(activePath(sections, '/admin/usage')).toBeUndefined()
    expect(activePath(sections, '/admin/usage/users')).toBeUndefined()
    expect(activePath(sections, '/admin/gateway/traffic')).toBe('/admin/gateway/traffic')
    expect(activePath(sections, '/admin/gateway/unknown')).toBeUndefined()
    expect(activePath(sections, '/usage')).toBeUndefined()
  })
})
