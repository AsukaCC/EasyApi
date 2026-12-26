import { onMounted } from '@/ui/state'
import LoginLayout from '@/components/auth/LoginLayout'
import { LiquidCard } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores'
import { siteDisplayName } from '@/utils/siteName'
import SiteLogo from '@/components/common/SiteLogo'
import * as ui from '@/ui/view'
import './AuthLayout.css'

export default ui.view('AuthLayout', ['variant'], [], [], (ctx) => {
  const appStore = useAppStore()
  const { t } = useI18n()

  onMounted(() => {
    appStore.fetchPublicSettings()
  })

  return () => {
    const name = siteDisplayName(appStore.siteName)
    const logo = appStore.siteLogo

    if (ctx.props.variant === 'login') {
      return (
        <LoginLayout name={name} logo={logo} footer={ctx.slot('footer', {})}>
          {ctx.slot('default', {})}
        </LoginLayout>
      )
    }

    return (
      <main className="auth-layout">
        <div className="auth-layout__content">
          <header className="flex min-w-0 items-center justify-center gap-3">
            <SiteLogo src={logo} className="size-10" customClassName="rounded-xl" />
            <h1 className="min-w-0 text-xl font-semibold text-foreground wrap-anywhere">{name}</h1>
          </header>
          <LiquidCard
            glass={false}
            className="min-w-0 gap-6 overflow-visible rounded-2xl border border-border p-5 shadow-md ring-0 sm:p-8 [@media(max-height:30rem)]:gap-3 [@media(max-height:30rem)]:py-3"
          >
            {ctx.slot('default', {})}
            {ctx.slots.footer && (
              <div className="text-center text-sm text-muted-foreground">{ctx.slot('footer', {})}</div>
            )}
          </LiquidCard>
          <footer className="text-center text-xs leading-relaxed text-muted-foreground wrap-anywhere">
            © {new Date().getFullYear()} {name}. {t('home.footer.allRightsReserved')}
          </footer>
        </div>
      </main>
    )
  }
})
