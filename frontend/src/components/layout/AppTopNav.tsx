import { SheetTrigger } from '@asukacc/liquid-sc/sheet'
import { LiquidButton, buttonVariants } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import SiteLogo from '@/components/common/SiteLogo'
import { useI18n } from '@/i18n'
import { RouterLink } from '@/router/navigation'
import './AppTopNav.css'

interface Props {
  title: string
  home: string
  logo: string
  unread: number
}

// The small-screen bar has no independent menu. It opens the same sidebar
// that is in the document flow on wider screens.
export default function AppTopNav({ title, home, logo, unread }: Props) {
  const { t } = useI18n()
  return (
    <header className="mobile-bar">
      <SheetTrigger render={<LiquidButton variant="ghost" size="icon-lg" className="nav-toggle"
        aria-label={t('nav.openSidebar')}
        aria-description={unread > 0 ? t('nav.unreadTickets', { count: unread }) : undefined} />}>
        <Icon name="menu" size="md" strokeWidth={1.8} />
        {unread > 0 && <span aria-hidden="true" className="nav-unread-dot" />}
      </SheetTrigger>
      <span className="min-w-0 truncate text-sm font-semibold">{title}</span>
      <RouterLink to={home} className={buttonVariants({ variant: 'ghost', size: 'icon-lg' })} aria-label={t('nav.goToDashboard')}>
        <SiteLogo src={logo} className="size-7" />
      </RouterLink>
    </header>
  )
}
