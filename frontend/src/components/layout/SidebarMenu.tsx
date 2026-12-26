import { useId, useLayoutEffect, useRef, useState, type MouseEvent, type ReactElement } from 'react'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@asukacc/liquid-sc/popover'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { LiquidBadge, LiquidButton, buttonVariants } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { useI18n } from '@/i18n'
import { RouterLink } from '@/router/navigation'
import { useAppStore, useOnboardingStore } from '@/stores'
import { sanitizeSvg } from '@/utils/sanitize'
import { activePath, type NavItem, type NavSection, type Workspace } from './navigationItems'

export function RailHint({ label, children }: { label: string; children: ReactElement }) {
  return (
    <Tooltip>
      <TooltipTrigger render={children} />
      <TooltipContent side="right" sideOffset={12} glass={false} className="wrap-anywhere">{label}</TooltipContent>
    </Tooltip>
  )
}

const navLink = buttonVariants({ variant: 'ghost', className: 'nav-item' })
const guides: Record<string, string> = {
  '/admin/groups': '#sidebar-group-manage',
  '/admin/accounts': '#sidebar-channel-manage',
  '/keys': '[data-tour="sidebar-my-keys"]',
}

function ItemIcon({ item }: { item: NavItem }) {
  if (item.iconSvg) {
    const svg = sanitizeSvg(item.iconSvg)
    if (svg) return <span aria-hidden="true" className="nav-custom-icon" dangerouslySetInnerHTML={{ __html: svg }} />
  }
  return <Icon name={item.icon} size="md" strokeWidth={1.65} />
}

interface LinkProps {
  item: NavItem
  active?: string
  compact: boolean
  navigate: () => void
  sub?: boolean
  skipTour?: boolean
}

function MenuLink({ item, compact, active, navigate, sub, skipTour }: LinkProps) {
  const { t } = useI18n()
  const tour = useOnboardingStore()
  // Tour steps open the full menu before locating a link. A tablet rail can
  // remain mounted behind the dialog and must never own the same selector.
  const selector = compact || skipTour ? undefined : guides[item.path]
  const count = item.badge ?? 0
  const label = count > 0 ? item.label + ' · ' + t('nav.unreadTickets', { count }) : item.label
  function follow(event: MouseEvent<HTMLAnchorElement>) {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || event.button !== 0) return
    if (selector && tour.isCurrentStep(selector)) tour.nextStep(500)
    navigate()
  }
  const link = (
    <RouterLink to={item.path} className={navLink} data-slot="nav-link" onClick={follow}
      id={selector?.startsWith('#') ? selector.slice(1) : undefined}
      data-tour={selector && item.path === '/keys' ? 'sidebar-my-keys' : undefined}
      aria-current={active === item.path ? 'page' : undefined} aria-label={label}>
      {!sub && <ItemIcon item={item} />}
      {!compact && <span className="nav-label">{item.label}</span>}
      {count > 0 && (compact ? <span className="nav-unread-dot" aria-hidden="true" /> :
        <LiquidBadge variant="info" size="sm" className="ms-auto shrink-0 tabular-nums">{count > 99 ? '99+' : count}</LiquidBadge>)}
    </RouterLink>
  )
  return compact ? <RailHint label={label}>{link}</RailHint> : link
}

function MenuGroup({ item, compact, active, navigate, drawer, revealAccounts }: LinkProps & {
  drawer: boolean; revealAccounts: boolean
}) {
  const { t } = useI18n()
  const [expanded, setExpanded] = useState<boolean>()
  const [flyout, setFlyout] = useState(false)
  const id = useId()
  const selected = item.children?.some(child => child.path === active) ?? false
  const accounts = item.path === '/admin/accounts'
  useLayoutEffect(() => {
    if (accounts && revealAccounts) setExpanded(true)
  }, [accounts, revealAccounts])
  const open = expanded ?? selected
  if (compact) {
    return (
      <Popover open={flyout} onOpenChange={setFlyout}>
        <PopoverTrigger openOnHover delay={160} closeDelay={160}
          render={<LiquidButton variant="ghost" className="nav-item" data-selected={selected || undefined}
            aria-label={item.label} />}>
          <ItemIcon item={item} />
        </PopoverTrigger>
        <PopoverContent side="right" align="start" sideOffset={12} glass={false} className="nav-flyout">
          <PopoverTitle className="px-3 py-1.5 text-xs font-semibold text-muted-foreground">{item.label}</PopoverTitle>
          {item.children?.map(child => <MenuLink key={child.path} item={child} compact={false} active={active} skipTour
            navigate={() => { setFlyout(false); navigate() }} />)}
        </PopoverContent>
      </Popover>
    )
  }

  const split = accounts && !drawer
  const caret = <Icon name="chevronDown" size="sm" className="nav-caret" />
  return (
    <div className="nav-branch" data-open={open || undefined}>
      {split ? (
        <div className="nav-split" data-selected={selected && !open || undefined}>
          <MenuLink item={item} active={open ? undefined : active} compact={false} navigate={navigate} />
          <LiquidButton variant="ghost" size="icon" glass={false} className="nav-expand"
            aria-expanded={open} aria-controls={id}
            aria-label={t(open ? 'nav.collapse' : 'nav.expand') + ' ' + item.label}
            onClick={() => setExpanded(!open)}>{caret}</LiquidButton>
        </div>
      ) : (
        <LiquidButton variant="ghost" className="nav-item" data-selected={selected && !open || undefined}
          aria-expanded={open} aria-controls={id} onClick={() => setExpanded(!open)}>
          <ItemIcon item={item} />
          <span className="nav-label">{item.label}</span>
          {caret}
        </LiquidButton>
      )}
      <div className="nav-children" id={id} hidden={!open}>
        {open && item.children?.map(child => (
          <MenuLink key={child.path} item={child} sub compact={false} active={active}
            navigate={navigate} skipTour={split} />
        ))}
      </div>
    </div>
  )
}

interface Props {
  sections: NavSection[]
  area: Workspace
  path: string
  compact: boolean
  drawer: boolean
  navigate: () => void
  guide?: string
}

export default function SidebarMenu({ sections, path, area, compact, drawer, navigate, guide }: Props) {
  const { t } = useI18n()
  const app = useAppStore()
  const scroll = useRef<HTMLElement>(null)
  const active = activePath(sections, path)
  const paths = sections.flatMap(section => section.items.map(item => item.path)).join('|')

  useLayoutEffect(() => {
    const node = scroll.current
    if (!node) return
    const key = area === 'admin' ? 'sidebarScrollTop' : 'personalSidebarScrollTop'
    if (!compact) node.scrollTop = app[key]
    return () => { if (!compact) app[key] = node.scrollTop }
  }, [area, app, compact])

  useLayoutEffect(() => {
    const node = scroll.current
    if (!node) return
    const rail = compact ? node.parentElement : null
    const fade = () => {
      node.toggleAttribute('data-above', node.scrollTop > 1)
      node.toggleAttribute('data-below', node.scrollTop + node.clientHeight < node.scrollHeight - 1)
    }
    const reveal = () => {
      // The tour positions its own link. The initial resize notification
      // must not immediately scroll the drawer back to the active route.
      if (guide) {
        fade()
        return
      }
      const selected = node.querySelector<HTMLElement>('[aria-current="page"], [data-selected="true"]')
      if (selected && rail && rail.scrollHeight > rail.clientHeight) {
        selected.scrollIntoView({ block: 'nearest' })
      } else if (selected) {
        const bounds = node.getBoundingClientRect()
        const rect = selected.getBoundingClientRect()
        if (rect.top < bounds.top || rect.bottom > bounds.bottom) {
          node.scrollTop += rect.top - bounds.top - (bounds.height - rect.height) / 2
          // Do not land partway through a label when opening a long menu.
          const first = Array.from(node.querySelectorAll<HTMLElement>('.nav-item, .nav-heading'))
            .find(item => item.getBoundingClientRect().bottom > bounds.top)
          if (first) node.scrollTop += first.getBoundingClientRect().top - bounds.top - 8
        }
      }
      fade()
    }
    reveal()
    node.addEventListener('scroll', fade, { passive: true })
    const resize = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(reveal)
    resize?.observe(node)
    if (rail) resize?.observe(rail)
    const changes = new MutationObserver(fade)
    changes.observe(node, { childList: true, subtree: true })
    return () => {
      node.removeEventListener('scroll', fade)
      resize?.disconnect()
      changes.disconnect()
    }
  }, [active, area, compact, paths, guide])

  return (
    <nav ref={scroll} aria-label={t('common.primaryNavigation')} className="nav-scroll">
      {sections.map(section => (
        <section key={section.key} className="nav-section" aria-label={section.label}>
          {!compact && section.key !== 'overview' && <h2 className="nav-heading">{section.label}</h2>}
          {section.items.map(item => item.children
            ? <MenuGroup key={item.path} item={item} compact={compact} active={active} navigate={navigate}
                drawer={drawer} revealAccounts={guide === '#sidebar-channel-manage'} />
            : <MenuLink key={item.path} item={item} compact={compact} active={active} navigate={navigate} />)}
        </section>
      ))}
    </nav>
  )
}
