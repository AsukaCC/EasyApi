import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { TooltipProvider } from '@asukacc/liquid-sc/tooltip'
import { observable, runInAction } from 'mobx'
import type { ComponentProps } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAppStore } from '@/stores'
import AppSidebar from '../AppSidebar'

const state = vi.hoisted(() => ({
  auth: { user: { id: 'sample-user', username: 'Demo', has_available_channels: false }, isAdmin: false, isSimpleMode: false },
  route: { path: '/keys', fullPath: '/keys' },
  push: vi.fn(),
  admin: vi.fn(), personal: vi.fn(), settings: { fetch: vi.fn() }, loadVersion: vi.fn(), checkVersion: vi.fn(),
}))

vi.mock('@/api/admin/system', () => ({}))

vi.mock('@/api/supportTickets', () => ({
  adminSupportTicketsAPI: { summary: state.admin },
  supportTicketsAPI: { summary: state.personal },
}))
vi.mock('@/stores/app', async () => {
  const { observable } = await import('mobx')
  const app = observable({
    docUrl: '', siteName: 'EasySub2api', cachedPublicSettings: { support_tickets_enabled: false },
    currentVersion: 'v1.2.3', siteVersion: '', loadRunningVersion: state.loadVersion, checkVersion: state.checkVersion,
    mobileOpen: false, sidebarCollapsed: false, sidebarScrollTop: 0, personalSidebarScrollTop: 0,
    setMobileOpen(value: boolean) { this.mobileOpen = value },
    setSidebarCollapsed(value: boolean) { this.sidebarCollapsed = value },
    toggleSidebar() { this.sidebarCollapsed = !this.sidebarCollapsed },
  })
  return { useAppStore: () => app }
})
vi.mock('@/stores', async () => ({
  useAppStore: (await import('@/stores/app')).useAppStore,
  useAuthStore: () => state.auth,
  useAdminSettingsStore: () => state.settings,
  useOnboardingStore: () => ({ isCurrentStep: () => false }),
}))
vi.mock('@/i18n', () => ({
  useI18n: () => ({ t: (key: string) => key, locale: { value: 'zh' } }),
  availableLocales: [],
}))
vi.mock('@/utils/format', () => ({ formatPoints: String }))
vi.mock('@/router/navigation', () => ({
  useRoute: () => state.route,
  useRouter: () => ({ push: state.push }),
  RouterLink: ({ to, onClick, ...props }: ComponentProps<'a'> & { to: string }) =>
    <a {...props} href={to} onClick={event => { onClick?.(event); event.preventDefault() }} />,
}))

const match = window.matchMedia
let width: number
function resize(next: number) {
  width = next
  fireEvent(window, new Event('resize'))
}

function mount() {
  const view = render(<TooltipProvider><AppSidebar pageTitle="Example" /></TooltipProvider>)
  return {
    ...view,
    visit(path: string) {
      act(() => runInAction(() => { state.route.path = state.route.fullPath = path }))
    },
  }
}

function asAdmin() {
  state.auth.isAdmin = true
  state.route.path = state.route.fullPath = '/admin/gateway'
}
const button = (name: string) => screen.getByRole('button', { name })

beforeEach(() => {
  vi.resetAllMocks()
  useAppStore().setMobileOpen(false)
  useAppStore().setSidebarCollapsed(false)
  useAppStore().siteName = 'EasySub2api'
  Object.assign(useAppStore(), { docUrl: '', contactInfo: '' })
  state.auth.user.has_available_channels = false
  Object.assign(useAppStore().cachedPublicSettings!, { available_channels_enabled: false })
  state.auth.isAdmin = false
  state.auth.isSimpleMode = false
  state.route = observable({ path: '/keys', fullPath: '/keys' })
  state.personal.mockResolvedValue({ data: { total: 1, unread: 1, feature_enabled: false } })
  state.admin.mockResolvedValue({ data: { total: 6, unread: 4 } })
  state.checkVersion.mockResolvedValue({ current_version: '1.2.3', latest_version: '1.2.3', build_type: 'source' })
  width = 1440
  vi.spyOn(window, 'matchMedia').mockImplementation(query => ({
    ...match(query), matches: width < Number(query.match(/width < (\d+)px/)?.[1]),
  }))
})

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

describe('unified navigation', () => {
  it.each([true, false])('keeps profile in the sidebar and configured documentation in the account menu (admin=%s)', async isAdmin => {
    if (isAdmin) asAdmin()
    const docUrl = 'https://docs.example.test/guide'
    Object.assign(useAppStore(), { docUrl, contactInfo: 'Example support' })
    mount()
    const profile = await screen.findByRole('link', { name: 'nav.profile' })
    expect(profile.getAttribute('href')).toBe('/profile')
    expect(profile.closest('nav')).toBe(screen.getByRole('navigation'))
    expect(profile.closest('section')?.getAttribute('aria-label')).toBe(isAdmin ? 'nav.systemManagement' : 'nav.workspace')
    expect(document.querySelector('.nav-footer a')).toBeNull()
    expect(profile.hasAttribute('aria-current')).toBe(false)
    fireEvent.click(button('common.userMenu'))
    const menu = within(await screen.findByRole('dialog'))
    expect(menu.getAllByRole('link').map(link => link.getAttribute('href'))).toEqual([docUrl])
    expect(menu.getByText('Example support')).toBeTruthy()
    expect(Boolean(menu.queryByRole('button', { name: 'onboarding.restartTour' }))).toBe(isAdmin)
    expect(menu.getByRole('button', { name: 'nav.logout' })).toBeTruthy()
  })

  it('keeps the active profile link accessible in both sidebar widths', async () => {
    const view = mount()
    view.visit('/profile')
    const current = () => screen.getByRole('link', { name: 'nav.profile' })
    await waitFor(() => expect(current().getAttribute('aria-current')).toBe('page'))
    expect(current().textContent).toContain('nav.profile')
    fireEvent.click(button('nav.collapseSidebar'))
    expect(current().getAttribute('aria-current')).toBe('page')
    expect(current().querySelector('.nav-label')).toBeNull()
    expect(current().closest('nav')).toBe(screen.getByRole('navigation'))
    expect(button('common.userMenu').hasAttribute('data-selected')).toBe(false)
    view.visit('/keys')
    await waitFor(() => expect(current().hasAttribute('aria-current')).toBe(false))
  })

  it('only shows channels when the current user has an accessible group', async () => {
    const config = useAppStore().cachedPublicSettings!
    const link = () => document.querySelector('a[href="/available-channels"]')
    config.available_channels_enabled = true
    const hidden = mount()
    await screen.findByText('nav.supportTickets')
    expect(link()).toBeNull()
    hidden.unmount()
    state.auth.user.has_available_channels = true
    mount()
    await screen.findByText('nav.supportTickets')
    expect(link()).toBeTruthy()
    act(() => runInAction(() => { config.available_channels_enabled = false }))
    expect(link()).toBeNull()
  })

  it('opens updates only from the version badge and keeps the current menu and route', async () => {
    asAdmin()
    state.route.fullPath = '/admin/gateway?filter=test#list'
    mount()
    await screen.findByText('4')
    const logo = screen.getByRole('link', { name: 'nav.goToDashboard' })
    const updates = button('nav.settingsUpdates')
    const name = screen.getByText('EasyApi')
    expect(logo.textContent).toBe('')
    expect(logo.querySelector('img')?.getAttribute('src')).toBe('/logo.svg')
    expect(logo.querySelector('img')?.className).not.toContain('rounded')
    expect(logo.getAttribute('href')).toBe('/admin/dashboard')
    expect(logo.nextElementSibling).toBe(name.parentElement)
    expect(name.closest('a,button')).toBeNull()
    expect(name.nextElementSibling).toBe(updates)
    expect(screen.queryByText(/Rust build/i)).toBeNull()
    fireEvent.click(name)
    fireEvent.click(name.parentElement!)
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(state.loadVersion).toHaveBeenCalledOnce()
    expect(updates.textContent).toBe('v1.2.3')
    expect(within(updates).getByText('v1.2.3')).toBeTruthy()
    expect(updates.getAttribute('aria-description')).toBe('v1.2.3')
    expect(updates.getAttribute('aria-haspopup')).toBe('dialog')
    expect(updates.getAttribute('aria-expanded')).toBe('false')
    expect(state.checkVersion).not.toHaveBeenCalled()
    expect(screen.getByRole('link', { current: 'page' }).getAttribute('href')).toBe('/admin/gateway')
    const settings = button('nav.settings')
    expect(settings.getAttribute('aria-expanded')).toBe('false')
    fireEvent.click(settings)
    expect(screen.getAllByRole('button', { name: 'nav.settingsUpdates' })).toHaveLength(1)
    expect(screen.queryByRole('link', { name: 'nav.settingsUpdates' })).toBeNull()
    fireEvent.click(button('nav.collapseSidebar'))
    expect(screen.queryByText('EasyApi')).toBeNull()
    const compact = button('nav.settingsUpdates')
    expect(compact.textContent).toBe('')
    expect(compact.getAttribute('aria-description')).toBe('v1.2.3')
    fireEvent.click(compact)
    const dialog = await screen.findByRole('dialog', { name: 'nav.settingsUpdates' })
    await within(dialog).findByText('version.upToDate')
    expect(state.checkVersion).toHaveBeenCalledOnce()
    expect(state.checkVersion).toHaveBeenCalledWith(false)
    expect(compact.getAttribute('aria-expanded')).toBe('true')
    fireEvent.keyDown(dialog, { key: 'Escape' })
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(compact.getAttribute('aria-expanded')).toBe('false')
    expect(state.route.fullPath).toBe('/admin/gateway?filter=test#list')
    expect(state.loadVersion).toHaveBeenCalledOnce()
  })

  it('keeps a configured project name outside the update trigger and exposes its full text', async () => {
    asAdmin()
    const name = 'Northwind · Example Workspace'
    useAppStore().siteName = '  ' + name + '  '
    mount()
    await screen.findByText('4')
    const title = screen.getByText(name)
    expect(title.getAttribute('title')).toBe(name)
    fireEvent.click(title)
    expect(state.checkVersion).not.toHaveBeenCalled()
    fireEvent.click(screen.getByText('v1.2.3'))
    await screen.findByRole('dialog', { name: 'nav.settingsUpdates' })
    expect(state.checkVersion).toHaveBeenCalledOnce()
  })

  it('ignores a phone tap on the name retargeted to the version, but accepts a direct tap', async () => {
    asAdmin()
    width = 390
    mount()
    fireEvent.click(button('nav.openSidebar'))
    const menu = within(await screen.findByRole('dialog'))
    const name = menu.getByText('EasyApi')
    const badge = menu.getByText('v1.2.3')
    const original = document.elementFromPoint
    const tap = (hit: Element) => {
      document.elementFromPoint = () => hit
      fireEvent(badge, Object.assign(new MouseEvent('pointerdown', { bubbles: true }), { pointerType: 'touch' }))
      fireEvent.click(badge, { detail: 1 })
    }
    try {
      tap(name)
      expect(useAppStore().mobileOpen).toBe(true)
      expect(state.checkVersion).not.toHaveBeenCalled()
      tap(badge)
      await screen.findByRole('dialog', { name: 'nav.settingsUpdates' })
      expect(state.checkVersion).toHaveBeenCalledOnce()
    } finally {
      document.elementFromPoint = original
    }
  })

  it('retains the admin shortcut across workspace switches and closes the phone drawer on activation', async () => {
    asAdmin()
    width = 390
    const view = mount()
    fireEvent.click(button('nav.openSidebar'))
    const adminMenu = within(await screen.findByRole('dialog'))
    fireEvent.click(adminMenu.getByRole('button', { name: 'nav.personalWorkspace' }))
    expect(state.push).toHaveBeenCalledWith('/dashboard')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    view.visit('/dashboard')
    fireEvent.click(button('nav.openSidebar'))
    const menu = within(await screen.findByRole('dialog'))
    expect(menu.getByRole('link', { name: 'nav.goToDashboard' }).getAttribute('href')).toBe('/dashboard')
    fireEvent.click(menu.getByText('EasyApi'))
    expect(useAppStore().mobileOpen).toBe(true)
    expect(state.checkVersion).not.toHaveBeenCalled()
    fireEvent.click(menu.getByRole('button', { name: 'nav.settingsUpdates' }))
    const dialog = await screen.findByRole('dialog', { name: 'nav.settingsUpdates' })
    await within(dialog).findByText('version.upToDate')
    expect(useAppStore().mobileOpen).toBe(false)
    expect(screen.getAllByRole('dialog')).toHaveLength(1)
    fireEvent.keyDown(dialog, { key: 'Escape' })
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    fireEvent.click(button('nav.openSidebar'))
    const reopened = within(await screen.findByRole('dialog'))
    expect(reopened.getByRole('button', { name: 'nav.personalWorkspace' }).getAttribute('aria-pressed')).toBe('true')
  })

  it('keeps system updates out of the simplified menu', async () => {
    asAdmin()
    state.auth.isSimpleMode = true
    mount()
    await screen.findByText('4')
    expect(screen.getByText('EasyApi')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'nav.settingsUpdates' })).toBeNull()
    expect(state.checkVersion).not.toHaveBeenCalled()
    expect(state.loadVersion).not.toHaveBeenCalled()
  })

  it('shows a historical inbox without fetching any management data for a user', async () => {
    mount()
    await screen.findByText('1')
    expect(screen.getByText('EasyApi')).toBeTruthy()
    expect(screen.getByRole('navigation').querySelector('a[href="/tickets"]')).toBeTruthy()
    expect(screen.queryByRole('group', { name: 'nav.switchWorkspace' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'nav.settingsUpdates' })).toBeNull()
    expect(state.checkVersion).not.toHaveBeenCalled()
    expect(state.loadVersion).not.toHaveBeenCalled()
    expect(state.admin).not.toHaveBeenCalled()
    expect(state.settings.fetch).not.toHaveBeenCalled()
    state.personal.mockResolvedValue({ data: { total: 1, unread: 0, feature_enabled: false } })
    fireEvent(window, new Event('support-tickets:updated'))
    await waitFor(() => expect(screen.queryByText('1')).toBeNull())
    expect(state.personal).toHaveBeenCalledTimes(2)
  })

  it('opens the dashboard for each workspace and follows history without leaking menu state', async () => {
    asAdmin()
    state.route.fullPath = '/admin/gateway?filter=test#list'
    const view = mount()
    await screen.findByText('4')
    fireEvent.click(button('nav.personalWorkspace'))
    expect(state.push).toHaveBeenCalledWith('/dashboard')
    expect(button('nav.adminWorkspace').getAttribute('aria-pressed')).toBe('true')
    view.visit('/dashboard')
    expect(screen.getByText('1')).toBeTruthy()
    expect(screen.queryByText('4')).toBeNull()
    const active = () => screen.getByRole('link', { current: 'page' }).getAttribute('href')
    expect(active()).toBe('/dashboard')
    expect(screen.getByRole('navigation').firstElementChild?.querySelector('h2')).toBeNull()
    expect(screen.getByRole('navigation').firstElementChild?.querySelector('a')?.getAttribute('href')).toBe('/dashboard')
    fireEvent.click(button('nav.adminWorkspace'))
    expect(state.push).toHaveBeenLastCalledWith('/admin/dashboard')
    view.visit('/admin/dashboard')
    expect(active()).toBe('/admin/dashboard')
    fireEvent.click(button('nav.adminWorkspace'))
    expect(state.push).toHaveBeenCalledTimes(2)
    view.visit('/dashboard')
    expect(active()).toBe('/dashboard')
    expect(button('nav.personalWorkspace').getAttribute('aria-pressed')).toBe('true')
    expect(state.settings.fetch).toHaveBeenCalledOnce()
    expect(state.admin).toHaveBeenCalledOnce()
    expect(state.personal).toHaveBeenCalledOnce()
  })

  it('can return to the current workspace dashboard from a compact menu', async () => {
    asAdmin()
    width = 820
    mount()
    await waitFor(() => expect(state.admin).toHaveBeenCalledOnce())
    fireEvent.click(button('nav.adminWorkspace'))
    expect(state.push).toHaveBeenCalledWith('/admin/dashboard')
  })

  it('preserves the desktop collapse preference while switching between layout sizes', async () => {
    mount()
    await screen.findByText('1')
    fireEvent.click(button('nav.collapseSidebar'))
    expect(button('nav.expandSidebar').getAttribute('aria-expanded')).toBe('false')
    resize(767)
    expect(screen.queryByRole('navigation')).toBeNull()
    expect(screen.getByText('Example')).toBeTruthy()
    resize(768)
    expect(screen.getByRole('navigation').closest('aside')?.hasAttribute('data-compact')).toBe(true)
    resize(1100)
    fireEvent.click(button('nav.expandSidebar'))
    expect(button('nav.collapseSidebar').getAttribute('aria-expanded')).toBe('true')
  })

  it.each(['nav.usage', 'nav.profile'])('closes the single mobile drawer after following %s', async label => {
    width = 390
    mount()
    await waitFor(() => expect(button('nav.openSidebar').hasAttribute('aria-description')).toBe(true))
    fireEvent.click(button('nav.openSidebar'))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getAllByRole('navigation')).toHaveLength(1)
    fireEvent.click(within(dialog).getByRole('link', { name: label }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('restores the collapsed desktop menu after the guide temporarily reveals a personal link', async () => {
    asAdmin()
    mount()
    await screen.findByText('4')
    fireEvent.click(button('nav.collapseSidebar'))
    fireEvent(window, new CustomEvent('app:open-personal-menu', { detail: '[data-tour="sidebar-my-keys"]' }))
    expect(document.querySelector('[data-tour="sidebar-my-keys"]')?.getAttribute('href')).toBe('/keys')
    fireEvent(window, new Event('app:finish-menu-guide'))
    expect(state.push).not.toHaveBeenCalled()
    expect(button('nav.expandSidebar').getAttribute('aria-expanded')).toBe('false')
    expect(button('nav.adminWorkspace').getAttribute('aria-pressed')).toBe('true')
  })

  it('reveals a unique guide target from the tablet rail and dismisses the drawer on finish', async () => {
    asAdmin()
    width = 820
    mount()
    await waitFor(() => expect(state.admin).toHaveBeenCalledOnce())
    act(() => { window.dispatchEvent(new CustomEvent('app:open-admin-menu', { detail: '#sidebar-channel-manage' })) })
    await waitFor(() => expect(document.querySelectorAll('#sidebar-channel-manage')).toHaveLength(1))
    expect(document.querySelector('#sidebar-channel-manage')?.closest('[data-drawer]')).toBeTruthy()
    fireEvent(window, new Event('app:finish-menu-guide'))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })
})
