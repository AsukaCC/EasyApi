import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import type { ComponentProps } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@asukacc/liquid-sc/tooltip'
import { adminSections, personalSections, type NavSection } from '../navigationItems'
import SidebarMenu from '../SidebarMenu'

const state = vi.hoisted(() => ({
  app: { sidebarScrollTop: 0, personalSidebarScrollTop: 0 },
  guide: { isCurrentStep: vi.fn(), nextStep: vi.fn() },
}))
vi.mock('@/stores', () => ({ useAppStore: () => state.app, useOnboardingStore: () => state.guide }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (name: string) => name }) }))
vi.mock('@/router/navigation', () => ({
  RouterLink: ({ to, onClick, ...props }: ComponentProps<'a'> & { to: string }) =>
    <a {...props} href={to} onClick={event => { onClick?.(event); event.preventDefault() }} />,
}))

const t = (key: string) => key
const admin = adminSections(t, { simple: false, payment: true, affiliate: true, ops: true, unread: 6 })
const personal = personalSections(t, { simple: false, payment: true, affiliate: true, channels: true, support: true, custom: [], tickets: null })
const navigate = vi.fn()

function menu(options: Partial<ComponentProps<typeof SidebarMenu>> = {}) {
  return render(
    <TooltipProvider>
      <SidebarMenu area="admin" sections={admin} path="/admin/gateway" compact={false}
        drawer={false} navigate={navigate} {...options} />
    </TooltipProvider>,
  )
}

beforeEach(() => {
  state.app.sidebarScrollTop = 0
  state.app.personalSidebarScrollTop = 0
  vi.resetAllMocks()
})
afterEach(cleanup)

describe('sidebar interactions', () => {
  it('keeps the scroll offsets for the two menus independent when routes remount', () => {
    const before = menu()
    const nav = screen.getByRole('navigation')
    nav.scrollTop = 310
    before.unmount()
    const next = menu({ area: 'personal', sections: personal, path: '/keys' })
    expect(screen.getByRole('navigation').scrollTop).toBe(0)
    screen.getByRole('navigation').scrollTop = 35
    next.unmount()
    menu()
    expect(screen.getByRole('navigation').scrollTop).toBe(310)
    expect(state.app.personalSidebarScrollTop).toBe(35)
  })

  it('opens mobile groups inline and only closes for a destination', () => {
    menu({ drawer: true })
    const group = screen.getByRole('button', { name: 'nav.accounts' })
    expect(group.getAttribute('aria-expanded')).toBe('false')
    fireEvent.click(group)
    expect(group.getAttribute('aria-expanded')).toBe('true')
    expect(navigate).not.toHaveBeenCalled()
    const link = screen.getByRole('link', { name: 'nav.accountMonitor' })
    expect(link.getAttribute('href')).toBe('/admin/accounts/monitor')
    fireEvent.click(link)
    expect(navigate).toHaveBeenCalledOnce()
  })

  it('directly reaches accounts from desktop, and can expand its list separately', () => {
    menu()
    expect(screen.getByRole('link', { name: 'nav.accounts' }).getAttribute('href')).toBe('/admin/accounts')
    fireEvent.click(screen.getByRole('button', { name: 'nav.expand nav.accounts' }))
    expect(navigate).not.toHaveBeenCalled()
    expect(screen.getByRole('link', { name: 'nav.accountList' }).getAttribute('href')).toBe('/admin/accounts')
    expect(document.querySelectorAll('#sidebar-channel-manage')).toHaveLength(1)
  })

  it('retains the active section after folding account details without marking a different page current', () => {
    menu({ path: '/admin/accounts/monitor' })
    fireEvent.click(screen.getByRole('button', { name: 'nav.collapse nav.accounts' }))
    const parent = screen.getByRole('link', { name: 'nav.accounts' })
    expect(parent.closest('[data-selected="true"]')).toBeTruthy()
    expect(parent.hasAttribute('aria-current')).toBe(false)
  })

  it('shows the selected child and a single current destination', () => {
    menu({ path: '/admin/users/point-changes' })
    const active = screen.getByRole('link', { name: 'nav.pointChanges' })
    expect(active.getAttribute('aria-current')).toBe('page')
    expect(document.querySelectorAll('[aria-current="page"]')).toHaveLength(1)
    expect(screen.getByRole('button', { name: 'nav.users' }).getAttribute('aria-expanded')).toBe('true')
  })

  it('exposes an accessible flyout in the rail outside the scrolling container', async () => {
    const { container } = menu({ compact: true })
    const users = screen.getByRole('button', { name: 'nav.users' })
    fireEvent.click(users)
    const link = await screen.findByRole('link', { name: 'nav.userList' })
    expect(container.contains(link)).toBe(false)
    expect(link.getAttribute('href')).toBe('/admin/users')
    fireEvent.click(link)
    await waitFor(() => expect(screen.queryByRole('link', { name: 'nav.userList' })).toBeNull())
    expect(navigate).toHaveBeenCalledOnce()
  })

  it('keeps guide selectors, follows normal clicks and ignores modified clicks', () => {
    state.guide.isCurrentStep.mockReturnValue(true)
    menu({ area: 'personal', sections: personal, path: '/dashboard' })
    const keys = screen.getByRole('link', { name: 'nav.apiKeys' })
    expect(keys.getAttribute('data-tour')).toBe('sidebar-my-keys')
    fireEvent.click(keys, { ctrlKey: true })
    expect(navigate).not.toHaveBeenCalled()
    fireEvent.click(keys)
    expect(navigate).toHaveBeenCalledOnce()
    expect(state.guide.nextStep).toHaveBeenCalledOnce()
  })

  it('keeps uploaded SVG colors, strips unsafe attributes and does not inject HTML from the label', () => {
    const sections: NavSection[] = [{ key: 'custom', label: 'Pages', items: [{
      path: '/custom/example', label: '<b>Label</b>', icon: 'grid',
      iconSvg: '<svg><circle fill="green" stroke="orange" onclick="noop()"/></svg>',
    }] }]
    const { container } = menu({ sections })
    const circle = container.querySelector('circle')
    expect(circle?.getAttribute('fill')).toBe('green')
    expect(circle?.getAttribute('stroke')).toBe('orange')
    expect(circle?.hasAttribute('onclick')).toBe(false)
    expect(container.querySelector('b')).toBeNull()
    expect(screen.getByText('<b>Label</b>')).toBeTruthy()
  })

  it('retains the unread counter when labels are hidden', () => {
    menu({ compact: true })
    const tickets = screen.getByRole('link', { name: /nav.ticketManagement/ })
    expect(tickets.getAttribute('aria-label')).toContain('nav.unreadTickets')
    expect(tickets.querySelector('.nav-unread-dot')).toBeTruthy()
  })
})
