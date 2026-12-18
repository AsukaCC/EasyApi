import { computed, onMounted } from '@/ui/state'
import { LiquidCard } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores'
import { sanitizeUrl } from '@/utils/url'
import './AuthLayout.css'

import * as ui from '@/ui/view'

export default ui.view('AuthLayout', [], [], [], (ctx) => {
  const appStore = useAppStore()
  const { t } = useI18n()

  const siteName = computed(() => appStore.siteName || 'EasySub2api')
  const siteLogo = computed(() =>
    sanitizeUrl(appStore.siteLogo || '', { allowRelative: true, allowDataUrl: true }),
  )
  const siteSubtitle = computed(
    () => appStore.cachedPublicSettings?.site_subtitle || t('common.defaultSiteSubtitle'),
  )
  const settingsLoaded = computed(() => appStore.publicSettingsLoaded)

  const currentYear = computed(() => new Date().getFullYear())

  onMounted(() => {
    appStore.fetchPublicSettings()
  })

  const $ = ui.bindings({ siteLogo, siteName, siteSubtitle, settingsLoaded, currentYear, t })
  return () => (
    <main data-s-5dc3bd480="" className="auth-layout">
      {
        <div data-s-5dc3bd480="" className="auth-layout__content">
          {
            <header data-s-5dc3bd480="" className="auth-layout__brand">
              {$.settingsLoaded ? (
                <>
                  {
                    <img
                      {...ui.dom({
                        'data-s-5dc3bd480': '',
                        src: $.siteLogo || '/logo.svg',
                        alt: '',
                        width: '40',
                        height: '40',
                      })}
                    />
                  }
                  {<h1 data-s-5dc3bd480="">{ui.text($.siteName)}</h1>}
                  {<p data-s-5dc3bd480="">{ui.text($.siteSubtitle)}</p>}
                </>
              ) : null}
            </header>
          }
          {
            <LiquidCard {...ui.props({ 'data-s-5dc3bd480': '', className: 'auth-layout__form' })}>
              {ctx.slot('default', { 'data-s-5dc3bd480': '' })}
            </LiquidCard>
          }
          {ctx.slots.footer ? (
            <div data-s-5dc3bd480="" className="auth-layout__links">
              {ctx.slot('footer', { 'data-s-5dc3bd480': '' })}
            </div>
          ) : null}
          {
            <footer data-s-5dc3bd480="">
              {' © '}
              {ui.text($.currentYear)} {ui.text($.siteName)}
              {'. '}
              {ui.text($.t('home.footer.allRightsReserved'))}
            </footer>
          }
        </div>
      }
    </main>
  )
})
