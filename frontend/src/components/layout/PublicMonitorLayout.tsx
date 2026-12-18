import { computed, ref } from '@/ui/state'
import { buttonVariants } from '@asukacc/liquid-sc/button'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import LocaleSwitcher from '@/components/common/LocaleSwitcher'
import { useAppStore } from '@/stores/app'
import { sanitizeUrl } from '@/utils/url'
import { RouterLink } from '@/router/navigation'
import './PublicMonitorLayout.css'

import * as ui from '@/ui/view'

export default ui.view('PublicMonitorLayout', [], [], [], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const isDark = ref(document.documentElement.classList.contains('dark'))

  const siteName = computed(
    () => appStore.cachedPublicSettings?.site_name || appStore.siteName || 'EasySub2api',
  )
  const siteLogo = computed(() =>
    sanitizeUrl(appStore.cachedPublicSettings?.site_logo || appStore.siteLogo || '', {
      allowRelative: true,
      allowDataUrl: true,
    }),
  )
  const currentYear = new Date().getFullYear()

  function toggleTheme() {
    isDark.value = !isDark.value
    document.documentElement.classList.toggle('dark', isDark.value)
    localStorage.setItem('theme', isDark.value ? 'dark' : 'light')
  }

  const $ = ui.bindings({ siteLogo, siteName, isDark, t, toggleTheme, buttonVariants, currentYear })
  return () => (
    <div data-s-14e1b0fe0="" className="public-monitor-layout">
      {
        <header data-s-14e1b0fe0="" className="public-monitor-layout__header">
          {
            <div data-s-14e1b0fe0="" className="public-monitor-layout__bar">
              {
                <RouterLink
                  {...ui.props({
                    'data-s-14e1b0fe0': '',
                    to: '/home',
                    className: 'public-monitor-layout__brand',
                  })}
                >
                  {
                    <img
                      {...ui.dom({
                        'data-s-14e1b0fe0': '',
                        src: $.siteLogo || '/logo.svg',
                        alt: '',
                        className: 'public-monitor-layout__logo',
                      })}
                    />
                  }
                  {<span data-s-14e1b0fe0="">{ui.text($.siteName)}</span>}
                </RouterLink>
              }
              {
                <div data-s-14e1b0fe0="" className="public-monitor-layout__actions">
                  {<LocaleSwitcher {...ui.props({ 'data-s-14e1b0fe0': '' })} />}
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-14e1b0fe0': '',
                        variant: 'outline',
                        size: 'icon',
                        type: 'button',
                        className: 'public-monitor-layout__icon-button',
                        title: $.isDark ? $.t('home.switchToLight') : $.t('home.switchToDark'),
                        'aria-label': $.isDark ? $.t('home.switchToLight') : $.t('home.switchToDark'),
                        onClick: $.toggleTheme,
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-14e1b0fe0': '',
                            name: $.isDark ? 'sun' : 'moon',
                            size: 'md',
                          })}
                        />
                      }
                    </LiquidButton>
                  }
                  {
                    <RouterLink
                      {...ui.props({
                        'data-s-14e1b0fe0': '',
                        to: '/login',
                        className: $.buttonVariants({
                          variant: 'outline',
                        }),
                      })}
                    >
                      {ui.text($.t('home.login'))}
                    </RouterLink>
                  }
                </div>
              }
            </div>
          }
        </header>
      }
      {
        <main data-s-14e1b0fe0="" className="public-monitor-layout__main">
          {ctx.slot('default', { 'data-s-14e1b0fe0': '' })}
        </main>
      }
      {
        <footer data-s-14e1b0fe0="" className="public-monitor-layout__footer">
          {' © '}
          {ui.text($.currentYear)} {ui.text($.siteName)}
        </footer>
      }
    </div>
  )
})
