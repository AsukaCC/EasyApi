import { computed } from '@/ui/state'
import { buttonVariants } from '@asukacc/liquid-sc/button'
import { useI18n } from '@/i18n'
import { sanitizeUrl } from '@/utils/url'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { RouterLink } from '@/router/navigation'
import './PlazaNavBar.css'

import * as ui from '@/ui/view'

export default ui.view('PlazaNavBar', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()

  const settings = computed(() => appStore.cachedPublicSettings)
  const siteName = computed(() => settings.value?.site_name || 'EasySub2api')
  const siteLogo = computed(() =>
    sanitizeUrl(settings.value?.site_logo || '', { allowRelative: true, allowDataUrl: true }),
  )
  const isAuthenticated = computed(() => authStore.isAuthenticated)
  const backTarget = computed(() => (authStore.isAdmin ? '/admin/dashboard' : '/dashboard'))

  const $ = ui.bindings({ siteLogo, siteName, settings, backTarget, buttonVariants, t, isAuthenticated })
  return () => (
    <header data-s-47fcf9e0f="" className="floating-nav-wrap plaza-nav">
      {
        <div data-s-47fcf9e0f="" className="floating-nav-shell plaza-nav__bar">
          {
            <RouterLink
              {...ui.props({
                'data-s-47fcf9e0f': '',
                to: '/home',
                className: 'components-model-plaza-plaza-nav-bar__panel-2 plaza-nav__brand',
              })}
            >
              {$.settings ? (
                <>
                  {
                    <span data-s-47fcf9e0f="" className="components-model-plaza-plaza-nav-bar__text">
                      {
                        <img
                          {...ui.dom({
                            'data-s-47fcf9e0f': '',
                            src: $.siteLogo || '/logo.svg',
                            alt: 'Logo',
                            className: 'components-model-plaza-plaza-nav-bar__image',
                          })}
                        />
                      }
                    </span>
                  }
                  {
                    <span data-s-47fcf9e0f="" className="components-model-plaza-plaza-nav-bar__text-2">
                      {ui.text($.siteName)}
                    </span>
                  }
                </>
              ) : (
                <>
                  {
                    <span
                      data-s-47fcf9e0f=""
                      className="components-model-plaza-plaza-nav-bar__text-3"
                      aria-hidden="true"
                    />
                  }
                  {
                    <span
                      data-s-47fcf9e0f=""
                      className="components-model-plaza-plaza-nav-bar__text-4"
                      aria-hidden="true"
                    />
                  }
                </>
              )}
            </RouterLink>
          }
          {$.isAuthenticated ? (
            <RouterLink
              {...ui.props({
                'data-s-47fcf9e0f': '',
                to: $.backTarget,
                className: $.buttonVariants({
                  variant: 'default',
                  size: 'sm',
                }),
              })}
            >
              {ui.text($.t('modelPlaza.nav.backToDashboard'))}
            </RouterLink>
          ) : (
            <RouterLink
              {...ui.props({
                'data-s-47fcf9e0f': '',
                to: {
                  path: '/login',
                  query: {
                    redirect: '/model-plaza',
                  },
                },
                className: $.buttonVariants({
                  variant: 'default',
                  size: 'sm',
                }),
              })}
            >
              {ui.text($.t('modelPlaza.nav.login'))}
            </RouterLink>
          )}
        </div>
      }
    </header>
  )
})
