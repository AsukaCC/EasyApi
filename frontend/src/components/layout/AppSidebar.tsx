import { useEffect, useRef, useState, type MouseEvent, type PointerEvent } from 'react'
import { observer } from 'mobx-react-lite'
import { Sheet, SheetContent, SheetTitle, SheetTrigger } from '@asukacc/liquid-sc/sheet'
import { LiquidBadge, LiquidButton, buttonVariants } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { useI18n } from '@/i18n'
import { useAppStore, useAuthStore } from '@/stores'
import { RouterLink, useRoute, useRouter } from '@/router/navigation'
import { sanitizeUrl } from '@/utils/url'
import SystemUpdatesDialog from '@/views/admin/SystemUpdatesView'
import AppNavUserModule from './AppNavUserModule'
import AppTopNav from './AppTopNav'
import SidebarMenu, { RailHint } from './SidebarMenu'
import { useDeviceLayout, useNavigation } from './useNavigation'
import type { Workspace } from './navigationItems'
import './AppSidebar.css'

interface PickerProps {
  area: Workspace
  compact: boolean
  unread: Record<Workspace, number>
  select: (area: Workspace) => void
}

function WorkspacePicker({ area, compact, unread, select }: PickerProps) {
  const { t } = useI18n()
  return (
    <div className="nav-picker" role="group" aria-label={t('nav.switchWorkspace')}>
      {(['admin', 'personal'] as const).map(key => {
        const name = t(key === 'admin' ? 'nav.adminWorkspace' : 'nav.personalWorkspace')
        const hint = area !== key && unread[key] > 0
        const option = (
          <LiquidButton type="button" key={key} variant="ghost" size="sm" className="nav-choice"
            aria-label={name} aria-pressed={area === key} onClick={() => select(key)}
            aria-description={hint ? t('nav.unreadTickets', { count: unread[key] }) : undefined}>
            <Icon name={key === 'admin' ? 'grid' : 'user'} size={compact ? 'md' : 'sm'} />
            {!compact && <span className="truncate">{name}</span>}
            {hint && <span className="nav-unread-dot" aria-hidden="true" />}
          </LiquidButton>
        )
        return compact ? <RailHint label={name} key={key}>{option}</RailHint> : option
      })}
    </div>
  )
}

export default observer(function AppSidebar({ pageTitle }: { pageTitle: string }) {
  const auth = useAuthStore()
  const appStore = useAppStore()
  const route = useRoute()
  const router = useRouter()
  const { t } = useI18n()
  const layout = useDeviceLayout()
  const menus = useNavigation()
  const [choice, setChoice] = useState<Workspace>()
  const [guide, setGuide] = useState<string>()
  const [updatesOpen, setUpdatesOpen] = useState(false)
  const missedHeaderControl = useRef<Element | null>(null)
  const admin = auth.isAdmin
  const routeArea = route.path.startsWith('/admin/') ? 'admin' : 'personal'
  const area = admin ? choice ?? routeArea : 'personal'
  const desktop = layout === 'desktop'
  const tablet = layout === 'tablet'
  const compact = tablet || (appStore.sidebarCollapsed && !guide)
  const drawerOpen = !desktop && appStore.mobileOpen
  const siteLogo = sanitizeUrl(appStore.siteLogo || '', { allowRelative: true, allowDataUrl: true }) || '/logo.svg'
  const siteName = appStore.siteName?.trim()
  const projectName = siteName && siteName !== 'EasySub2api' ? siteName : 'EasyApi'
  const showUpdates = admin && !auth.isSimpleMode
  const fromBookmark = route.path === '/admin/dashboard' && route.hash === '#system-updates'
  const updatesVisible = showUpdates && (updatesOpen || fromBookmark)
  const version = (appStore.currentVersion || appStore.siteVersion || '').trim().replace(/^v(?=\d)/i, '')
  const versionLabel = version ? 'v' + version : ''
  const updateLabel = t('nav.settingsUpdates')
  const home = area === 'admin' ? '/admin/dashboard' : '/dashboard'

  useEffect(() => {
    if (showUpdates) void appStore.loadRunningVersion()
  }, [appStore, showUpdates])

  useEffect(() => {
    setChoice(undefined)
    setGuide(undefined)
    setUpdatesOpen(false)
    appStore.setMobileOpen(false)
  }, [appStore, route.fullPath, admin])

  useEffect(() => {
    if (desktop) appStore.setMobileOpen(false)
  }, [appStore, desktop])

  useEffect(() => {
    const reveal = (next: Workspace, target: string) => {
      if (next === 'admin' && !admin) return
      setChoice(next)
      setGuide(target)
      if (!desktop) appStore.setMobileOpen(true)
    }
    const showAdmin = (event: Event) => reveal('admin', (event as CustomEvent<string>).detail)
    const showPersonal = (event: Event) => reveal('personal', (event as CustomEvent<string>).detail)
    const finish = () => {
      if (!guide) return
      setGuide(undefined)
      setChoice(undefined)
      appStore.setMobileOpen(false)
    }
    window.addEventListener('app:finish-menu-guide', finish)
    window.addEventListener('app:open-admin-menu', showAdmin)
    window.addEventListener('app:open-personal-menu', showPersonal)
    return () => {
      window.removeEventListener('app:finish-menu-guide', finish)
      window.removeEventListener('app:open-admin-menu', showAdmin)
      window.removeEventListener('app:open-personal-menu', showPersonal)
    }
  }, [appStore, admin, desktop, guide])

  function close() {
    appStore.setMobileOpen(false)
    setGuide(undefined)
  }

  function closeUpdates() {
    setUpdatesOpen(false)
    if (fromBookmark) void router.replace({ path: route.path, query: route.query })
  }

  // Touch browsers can redirect a tap on the title or gap to a nearby
  // control, including changing the click coordinates. Check the original hit.
  function trackHeaderTap(event: PointerEvent<HTMLDivElement>) {
    missedHeaderControl.current = null
    if (event.pointerType !== 'touch' || !(event.target instanceof Element)) return
    const control = event.target.closest('a, button')
    if (control && !control.contains(document.elementFromPoint(event.clientX, event.clientY))) {
      missedHeaderControl.current = control
    }
  }

  function filterHeaderClick(event: MouseEvent<HTMLDivElement>) {
    const missed = missedHeaderControl.current
    missedHeaderControl.current = null
    if (event.detail && missed?.contains(event.target as Node)) {
      event.preventDefault()
      event.stopPropagation()
    }
  }

  function panel(rail: boolean, drawer: boolean) {
    const toggle = (
      <LiquidButton variant="ghost" size="icon" className="nav-toggle"
        aria-label={t(drawer ? 'nav.closeSidebar' : rail ? 'nav.expandSidebar' : 'nav.collapseSidebar')}
        aria-expanded={desktop ? !rail : undefined}
        onClick={drawer ? close : desktop ? () => appStore.toggleSidebar() : undefined}>
        <Icon name={drawer ? 'x' : rail ? 'chevronRight' : 'chevronLeft'} size="md" />
      </LiquidButton>
    )
    return (
      <aside className="nav-panel" data-compact={rail || undefined} data-drawer={drawer || undefined}
        aria-label={t(area === 'admin' ? 'nav.adminWorkspace' : 'nav.personalWorkspace')}>
        <div className="nav-head" onPointerDownCapture={trackHeaderTap} onClickCapture={filterHeaderClick}>
          <RouterLink className={buttonVariants({ variant: 'ghost', size: 'icon-lg', className: 'nav-brand' })}
            to={home} aria-label={t('nav.goToDashboard')} onClick={close}>
            <img src={siteLogo} className="size-8 shrink-0 rounded-lg object-contain" alt="" />
          </RouterLink>
          {(!rail || showUpdates) && (
            <div className="flex min-w-0 flex-col items-start gap-0.5">
              {!rail && <span className="nav-site max-w-full truncate" title={projectName}>{projectName}</span>}
              {showUpdates && (
                <RailHint label={versionLabel ? updateLabel + ' · ' + versionLabel : updateLabel}>
                  <LiquidButton type="button" variant="ghost" size="sm" className="nav-update"
                    aria-label={updateLabel} aria-description={versionLabel || undefined}
                    aria-haspopup="dialog" aria-expanded={updatesVisible}
                    onClick={() => { close(); setUpdatesOpen(true) }}>
                    <LiquidBadge variant="success" size="sm" glass={false}
                      className={rail ? 'nav-version [&>svg]:size-4.5!' : 'nav-version'}>
                      {!rail && versionLabel && <span className="truncate">{versionLabel}</span>}
                      <Icon name="arrowUpCircle" size={rail ? 'md' : 'xs'} strokeWidth={2} />
                    </LiquidBadge>
                  </LiquidButton>
                </RailHint>
              )}
            </div>
          )}
          {tablet && rail ? <SheetTrigger render={toggle} /> : toggle}
        </div>
        {admin && <WorkspacePicker area={area} compact={rail} unread={menus.unread}
          select={key => { setChoice(key); setGuide(undefined) }} />}
        <SidebarMenu key={area} area={area} path={route.path} sections={menus[area]} compact={rail}
          drawer={drawer} navigate={close} guide={guide} />
        <div className="nav-footer">
          <AppNavUserModule compact={rail} onNavigate={close} />
        </div>
      </aside>
    )
  }

  const navigation = desktop ? panel(compact, false) : (
    <Sheet modal={!guide} open={drawerOpen} onOpenChange={open => { if (open) appStore.setMobileOpen(true); else close() }}>
      {tablet ? panel(true, false) :
        <AppTopNav title={pageTitle} home={home} logo={siteLogo}
          unread={menus.unread.admin + menus.unread.personal} />}
      <SheetContent side="left" size="sm" showCloseButton={false} glass={false} className="nav-sheet"
        finalFocus={updatesVisible ? false : undefined}>
        <SheetTitle className="sr-only">{t('common.primaryNavigation')}</SheetTitle>
        {panel(false, true)}
      </SheetContent>
    </Sheet>
  )

  return (
    <>
      {navigation}
      {showUpdates && (
        <SystemUpdatesDialog open={updatesVisible} onClose={closeUpdates}
          returnFocus={() => document.querySelector<HTMLElement>('.mobile-bar .nav-toggle, .nav-panel:not([data-drawer]) .nav-update')} />
      )}
    </>
  )
})
