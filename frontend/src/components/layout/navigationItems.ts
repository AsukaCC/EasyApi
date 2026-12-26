import type { ComponentProps } from 'react'
import type Icon from '@/components/icons/Icon'
import type { CustomMenuItem } from '@/types'
import type { SupportTicketSummary } from '@/types/supportTicket'
import { gatewayPaths } from '@/router/gateway'
import { inGatewayScope } from '@/router/scope'

export type Workspace = 'admin' | 'personal'
export const workspaceHome = { admin: '/admin/dashboard', personal: '/dashboard' } as const
export type NavItem = {
  path: string
  label: string
  icon: ComponentProps<typeof Icon>['name']
  iconSvg?: string
  badge?: number
  visible?: boolean
  hideInSimpleMode?: boolean
  children?: NavItem[]
}

export type NavSection = { key: string; label: string; items: NavItem[] }
type Translate = (key: string) => string

function dashboardSection(t: Translate, area: Workspace): NavSection {
  return {
    key: 'overview',
    label: t(area === 'admin' ? 'nav.adminOverview' : 'nav.dashboard'),
    items: [{ path: workspaceHome[area], label: t('nav.dashboard'), icon: 'home' }],
  }
}

function profileItem(t: Translate): NavItem {
  return { path: '/profile', label: t('nav.profile'), icon: 'userCircle' }
}

function filterItems(items: NavItem[], simple: boolean): NavItem[] {
  return items.flatMap(item => {
    if (!inGatewayScope(item.path) || item.visible === false || (simple && item.hideInSimpleMode)) return []
    if (!item.children) return [item]
    const children = filterItems(item.children, simple)
    return children.length ? [{ ...item, children }] : []
  })
}

function visibleSections(sections: NavSection[], simple: boolean) {
  return sections.map(section => ({ ...section, items: filterItems(section.items, simple) }))
    .filter(section => section.items.length > 0)
}

interface PersonalOptions {
  simple: boolean
  affiliate: boolean | undefined
  channels: boolean | undefined
  support: boolean | undefined
  tickets: Pick<SupportTicketSummary, 'total' | 'unread' | 'feature_enabled'> | null
  custom: CustomMenuItem[]
}

export function personalSections(t: Translate, options: PersonalOptions): NavSection[] {
  const { simple, affiliate, channels, support, tickets, custom } = options
  const showTickets = support === true || tickets?.feature_enabled === true || (tickets?.total ?? 0) > 0
  return visibleSections([
    dashboardSection(t, 'personal'),
    {
      key: 'workspace', label: t('nav.workspace'),
      items: [
        { path: '/keys', label: t('nav.apiKeys'), icon: 'key' },
        { path: '/usage', label: t('nav.usage'), icon: 'chart', hideInSimpleMode: true },
        profileItem(t),
      ],
    },
    {
      key: 'billing', label: t('nav.personalBilling'),
      items: [
        { path: '/purchase', label: t('nav.recharge'), icon: 'creditCard' },
        { path: '/orders', label: t('nav.myOrders'), icon: 'document' },
        { path: '/redeem', label: t('nav.redeem'), icon: 'gift', hideInSimpleMode: true },
      ],
    },
    {
      key: 'services', label: t('nav.personalServices'),
      items: [
        { path: '/tickets', label: t('nav.supportTickets'), icon: 'chat', visible: showTickets, badge: tickets?.unread, hideInSimpleMode: true },
        { path: '/available-channels', label: t('nav.availableChannels'), icon: 'server', visible: channels === true, hideInSimpleMode: true },
        { path: '/affiliate', label: t('nav.affiliate'), icon: 'users', visible: affiliate === true },
      ],
    },
    {
      key: 'custom', label: t('nav.customPages'),
      items: custom.filter(item => item.visibility === 'user')
        .sort((a, b) => a.sort_order - b.sort_order)
        .map(item => ({ path: `/custom/${item.id}`, label: item.label, icon: 'grid', iconSvg: item.icon_svg })),
    },
  ], simple)
}

interface AdminOptions {
  simple: boolean
  payment: boolean
  affiliate: boolean
  unread: number
}

export function adminSections(t: Translate, options: AdminOptions): NavSection[] {
  const sections: NavSection[] = [
    dashboardSection(t, 'admin'),
    {
      key: 'gateway',
      label: t('nav.gateway'),
      items: [
        { path: gatewayPaths.policy, label: t('nav.gatewayPolicy'), icon: 'server' },
        { path: gatewayPaths.models, label: t('nav.gatewayModels'), icon: 'cube', hideInSimpleMode: true },
        { path: gatewayPaths.upstream, label: t('nav.gatewayUpstream'), icon: 'globe' },
        { path: gatewayPaths.rules, label: t('nav.gatewayRules'), icon: 'shield' },
        { path: gatewayPaths.traffic, label: t('nav.gatewayTraffic'), icon: 'chartBar' },
      ],
    },
    {
      key: 'resources',
      label: t('nav.resourceManagement'),
      items: [
        {
          path: '/admin/accounts',
          label: t('nav.accounts'),
          icon: 'globe',
          children: [
            { path: '/admin/accounts/monitor', label: t('nav.accountMonitor'), icon: 'chartBar' },
            { path: '/admin/accounts', label: t('nav.accountList'), icon: 'globe' },
            { path: '/admin/accounts/archive', label: t('nav.accountArchive'), icon: 'folder' },
            { path: '/admin/accounts/profit', label: t('nav.accountProfit'), icon: 'chart' },
          ],
        },
        { path: '/admin/groups', label: t('nav.groups'), icon: 'folder', hideInSimpleMode: true },
        { path: '/admin/proxies', label: t('nav.proxies'), icon: 'cloud' },
      ],
    },
    {
      key: 'users-business',
      label: t('nav.userBusinessManagement'),
      items: [
        {
          path: '/admin/users',
          label: t('nav.users'),
          icon: 'users',
          hideInSimpleMode: true,
          children: [
            { path: '/admin/users', label: t('nav.userList'), icon: 'users' },
            {
              path: '/admin/users/point-changes',
              label: t('nav.pointChanges'),
              icon: 'chart',
            },
          ],
        },
        {
          path: '/admin/tickets',
          label: t('nav.ticketManagement'),
          icon: 'chat',
          badge: options.unread,
        },
        {
          path: '/admin/orders',
          label: t('nav.orderManagement'),
          icon: 'document',
          hideInSimpleMode: true,
          children: [
            {
              path: '/admin/orders/dashboard',
              label: t('nav.paymentDashboard'),
              icon: 'chart',
              visible: options.payment,
            },
            {
              path: '/admin/orders',
              label: t('nav.orderManagement'),
              icon: 'document',
              visible: options.payment,
            },
            { path: '/admin/orders/settings', label: t('nav.settingsPayment'), icon: 'cog' },
          ],
        },
        { path: '/admin/redeem', label: t('nav.redeemCodes'), icon: 'badge', hideInSimpleMode: true },
        { path: '/admin/promo-codes', label: t('nav.promoCodes'), icon: 'gift', hideInSimpleMode: true },
        {
          path: '/admin/affiliates',
          label: t('nav.affiliateManagement'),
          icon: 'share',
          hideInSimpleMode: true,
          children: [
            {
              path: '/admin/affiliates/invites',
              label: t('nav.affiliateInviteRecords'),
              icon: 'users',
            },
            {
              path: '/admin/affiliates/rebates',
              label: t('nav.affiliateRebateRecords'),
              icon: 'document',
              visible: options.affiliate,
            },
            {
              path: '/admin/affiliates/transfers',
              label: t('nav.affiliateTransferRecords'),
              icon: 'creditCard',
              visible: options.affiliate,
            },
            { path: '/admin/affiliates/settings', label: t('nav.settingsAffiliate'), icon: 'cog' },
          ],
        },
        { path: '/admin/announcements', label: t('nav.announcements'), icon: 'bell' },
      ],
    },
    {
      key: 'operations-security',
      label: t('nav.operationsSecurity'),
      items: [
        { path: '/admin/risk-control', label: t('nav.contentModeration'), icon: 'shield' },
        { path: '/admin/audit-logs', label: t('nav.auditLogs'), icon: 'clipboard', hideInSimpleMode: true },
      ],
    },
    {
      key: 'system',
      label: t('nav.systemManagement'),
      items: [
        {
          path: '/admin/settings',
          label: t('nav.settings'),
          icon: 'cog',
          hideInSimpleMode: true,
          children: [
            { path: '/admin/settings', label: t('nav.settingsPlatform'), icon: 'home' },
            { path: '/admin/settings/access', label: t('nav.settingsAccess'), icon: 'users' },
            { path: '/admin/settings/operations', label: t('nav.settingsOperations'), icon: 'cog' },
          ],
        },
        profileItem(t),
      ],
    },
  ]
  if (options.simple) {
    sections.find(section => section.key === 'resources')?.items.push({
      path: '/keys', label: t('nav.apiKeys'), icon: 'key',
    })
    sections.find(section => section.key === 'system')?.items.unshift({
      path: '/admin/settings', label: t('nav.settings'), icon: 'cog',
    })
  }
  return visibleSections(sections, options.simple)
}

// Match a leaf before highlighting a parent, including the gateway index
// and paths that have both a landing page and a distinct subpage.
export function activePath(sections: NavSection[], path: string): string | undefined {
  const leaves = sections.flatMap(section => section.items.flatMap(item => item.children ?? [item]))
  const exact = leaves.find(item => item.path === path)
  if (exact) return exact.path
  return leaves.filter(item => item.path !== gatewayPaths.policy && path.startsWith(item.path + '/'))
    .sort((a, b) => b.path.length - a.path.length)[0]?.path
}
