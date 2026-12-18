import { LiquidButton } from '@/components/liquid'
import { buttonVariants } from '@asukacc/liquid-sc/button'
import { ref, computed, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAuthStore, useAppStore } from '@/stores'
import LocaleSwitcher from '@/components/common/LocaleSwitcher'
import Icon from '@/components/icons/Icon'
import { sanitizeUrl } from '@/utils/url'
import { RouterLink } from '@/router/navigation'
import './HomeView.css'

import * as ui from '@/ui/view'

export default ui.view('HomeView', [], [], [], (_ctx) => {
  const homeLoginLinkClass = buttonVariants({ variant: 'default', size: 'sm' })

  const { t } = useI18n()

  const authStore = useAuthStore()
  const appStore = useAppStore()

  // Site settings - directly from appStore (already initialized from injected config)
  const siteName = computed(
    () => appStore.cachedPublicSettings?.site_name || appStore.siteName || 'EasySub2api',
  )
  const siteLogo = computed(() =>
    sanitizeUrl(appStore.cachedPublicSettings?.site_logo || appStore.siteLogo || '', {
      allowRelative: true,
      allowDataUrl: true,
    }),
  )
  const siteSubtitle = computed(
    () => appStore.cachedPublicSettings?.site_subtitle || 'AI API Gateway Platform',
  )
  const docUrl = computed(() => sanitizeUrl(appStore.cachedPublicSettings?.doc_url || appStore.docUrl || ''))
  const homeContent = computed(() => appStore.cachedPublicSettings?.home_content || '')
  const hasHomeContent = computed(() => homeContent.value.trim().length > 0)
  const compactHomeEnabled = computed(() => appStore.cachedPublicSettings?.compact_home_enabled === true)
  // 模型广场为 opt-in 功能:仅在设置明确开启时展示入口
  const showModelPlaza = computed(() => appStore.cachedPublicSettings?.model_plaza_enabled === true)

  // Check if homeContent is a URL (for iframe display)
  const isHomeContentUrl = computed(() => {
    const content = homeContent.value.trim()
    return content.startsWith('http://') || content.startsWith('https://')
  })

  // Theme
  const isDark = ref(document.documentElement.classList.contains('dark'))

  // GitHub URL
  const githubUrl = 'https://github.com/AsukaCC/EasySub2api'

  // Auth state
  const isAuthenticated = computed(() => authStore.isAuthenticated)
  const isAdmin = computed(() => authStore.isAdmin)
  const dashboardPath = computed(() => (isAdmin.value ? '/admin/dashboard' : '/dashboard'))
  const userInitial = computed(() => {
    const user = authStore.user
    if (!user || !user.email) return ''
    return user.email.charAt(0).toUpperCase()
  })

  // Current year for footer
  const currentYear = computed(() => new Date().getFullYear())

  // Toggle theme
  function toggleTheme() {
    isDark.value = !isDark.value
    document.documentElement.classList.toggle('dark', isDark.value)
    localStorage.setItem('theme', isDark.value ? 'dark' : 'light')
  }

  // Initialize theme
  function initTheme() {
    const savedTheme = localStorage.getItem('theme')
    if (savedTheme === 'dark' || (!savedTheme && window.matchMedia('(prefers-color-scheme: dark)').matches)) {
      isDark.value = true
      document.documentElement.classList.add('dark')
    }
  }

  onMounted(() => {
    initTheme()

    // Check auth state
    authStore.checkAuth()

    // Ensure public settings are loaded (will use cache if already loaded from injected config)
    if (!appStore.publicSettingsLoaded) {
      appStore.fetchPublicSettings()
    }
  })

  const $ = ui.bindings({
    homeContent,
    isHomeContentUrl,
    hasHomeContent,
    siteLogo,
    siteName,
    docUrl,
    t,
    showModelPlaza,
    isDark,
    toggleTheme,
    isAuthenticated,
    dashboardPath,
    siteSubtitle,
    currentYear,
    compactHomeEnabled,
    userInitial,
    homeLoginLinkClass,
    githubUrl,
  })
  return () =>
    $.hasHomeContent ? (
      <div data-s-99762d844="" className="views-home-view__panel">
        {$.isHomeContentUrl ? (
          <iframe
            {...ui.dom({
              'data-s-99762d844': '',
              src: $.homeContent.trim(),
              className: 'views-home-view__iframe',
              allowFullScreen: true,
            })}
          />
        ) : (
          <div {...ui.dom({ 'data-s-99762d844': '', dangerouslySetInnerHTML: { __html: $.homeContent } })} />
        )}
      </div>
    ) : $.compactHomeEnabled ? (
      <div data-s-99762d844="" data-testid="compact-home" className="views-home-view__panel-2">
        {
          <header data-s-99762d844="" className="floating-nav-wrap">
            {
              <nav data-s-99762d844="" className="floating-nav-shell views-home-view__floating-nav">
                {
                  <div data-s-99762d844="" className="views-home-view__panel-3">
                    {
                      <img
                        {...ui.dom({
                          'data-s-99762d844': '',
                          src: $.siteLogo || '/logo.svg',
                          alt: 'Logo',
                          className: 'views-home-view__image',
                        })}
                      />
                    }
                    {
                      <span data-s-99762d844="" className="views-home-view__text">
                        {ui.text($.siteName)}
                      </span>
                    }
                  </div>
                }
                {
                  <div data-s-99762d844="" className="views-home-view__panel-4">
                    {<LocaleSwitcher {...ui.props({ 'data-s-99762d844': '' })} />}
                    {$.docUrl ? (
                      <a
                        {...ui.dom({
                          'data-s-99762d844': '',
                          href: $.docUrl,
                          target: '_blank',
                          rel: 'noopener noreferrer',
                          className: 'views-home-view__link',
                          title: $.t('home.viewDocs'),
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-99762d844': '', name: 'book', size: 'md' })} />}
                      </a>
                    ) : null}
                    {$.showModelPlaza ? (
                      <RouterLink
                        {...ui.props({
                          'data-s-99762d844': '',
                          to: '/model-plaza',
                          className: 'views-home-view__link views-home-view__plaza-button',
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-99762d844': '', name: 'sparkles', size: 'md' })} />}
                        {<span data-s-99762d844="">{ui.text($.t('nav.modelPlaza'))}</span>}
                      </RouterLink>
                    ) : null}
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-99762d844': '',
                          variant: 'ghost',
                          className: 'views-home-view__link',
                          title: $.isDark ? $.t('home.switchToLight') : $.t('home.switchToDark'),
                          onClick: $.toggleTheme,
                        })}
                      >
                        {$.isDark ? (
                          <Icon {...ui.props({ 'data-s-99762d844': '', name: 'sun', size: 'md' })} />
                        ) : (
                          <Icon {...ui.props({ 'data-s-99762d844': '', name: 'moon', size: 'md' })} />
                        )}
                      </LiquidButton>
                    }
                    {
                      <RouterLink
                        {...ui.props({
                          'data-s-99762d844': '',
                          to: $.isAuthenticated ? $.dashboardPath : '/login',
                          className: 'views-home-view__router-link',
                        })}
                      >
                        {ui.text($.isAuthenticated ? $.t('home.dashboard') : $.t('home.login'))}
                      </RouterLink>
                    }
                  </div>
                }
              </nav>
            }
          </header>
        }
        {
          <main data-s-99762d844="" className="views-home-view__main">
            {
              <div data-s-99762d844="" className="views-home-view__panel-5">
                {
                  <img
                    {...ui.dom({
                      'data-s-99762d844': '',
                      src: $.siteLogo || '/logo.svg',
                      alt: 'Logo',
                      className: 'views-home-view__image-2',
                    })}
                  />
                }
                {
                  <h1 data-s-99762d844="" className="views-home-view__heading">
                    {ui.text($.siteName)}
                  </h1>
                }
                {
                  <p data-s-99762d844="" className="views-home-view__description">
                    {ui.text($.siteSubtitle)}
                  </p>
                }
                {
                  <RouterLink
                    {...ui.props({
                      'data-s-99762d844': '',
                      to: $.isAuthenticated ? $.dashboardPath : '/login',
                      className: 'views-home-view__router-link-2',
                    })}
                  >
                    {ui.text($.isAuthenticated ? $.t('home.goToDashboard') : $.t('home.login'))}
                  </RouterLink>
                }
              </div>
            }
          </main>
        }
        {
          <footer data-s-99762d844="" className="views-home-view__footer">
            {' © '}
            {ui.text($.currentYear)} {ui.text($.siteName)}
          </footer>
        }
      </div>
    ) : (
      <div data-s-99762d844="" className="views-home-view__panel-6">
        {
          <div data-s-99762d844="" className="views-home-view__panel-7">
            {<div data-s-99762d844="" className="views-home-view__panel-8" />}
            {<div data-s-99762d844="" className="views-home-view__panel-9" />}
            {<div data-s-99762d844="" className="views-home-view__panel-10" />}
            {<div data-s-99762d844="" className="views-home-view__panel-11" />}
            {<div data-s-99762d844="" className="views-home-view__panel-12" />}
          </div>
        }
        {
          <header data-s-99762d844="" className="floating-nav-wrap">
            {
              <nav data-s-99762d844="" className="floating-nav-shell views-home-view__floating-nav">
                {
                  <div data-s-99762d844="" className="views-home-view__panel-13">
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-14">
                        {
                          <img
                            {...ui.dom({
                              'data-s-99762d844': '',
                              src: $.siteLogo || '/logo.svg',
                              alt: 'Logo',
                              className: 'views-home-view__image-3',
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div data-s-99762d844="" className="views-home-view__panel-15">
                    {<LocaleSwitcher {...ui.props({ 'data-s-99762d844': '' })} />}
                    {$.docUrl ? (
                      <a
                        {...ui.dom({
                          'data-s-99762d844': '',
                          href: $.docUrl,
                          target: '_blank',
                          rel: 'noopener noreferrer',
                          className: 'views-home-view__link-2',
                          title: $.t('home.viewDocs'),
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-99762d844': '', name: 'book', size: 'md' })} />}
                      </a>
                    ) : null}
                    {$.showModelPlaza ? (
                      <RouterLink
                        {...ui.props({
                          'data-s-99762d844': '',
                          to: '/model-plaza',
                          className: 'views-home-view__link-2 views-home-view__plaza-button',
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-99762d844': '', name: 'sparkles', size: 'md' })} />}
                        {<span data-s-99762d844="">{ui.text($.t('nav.modelPlaza'))}</span>}
                      </RouterLink>
                    ) : null}
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-99762d844': '',
                          variant: 'ghost',
                          onClick: $.toggleTheme,
                          className: 'views-home-view__link-2',
                          title: $.isDark ? $.t('home.switchToLight') : $.t('home.switchToDark'),
                        })}
                      >
                        {$.isDark ? (
                          <Icon {...ui.props({ 'data-s-99762d844': '', name: 'sun', size: 'md' })} />
                        ) : (
                          <Icon {...ui.props({ 'data-s-99762d844': '', name: 'moon', size: 'md' })} />
                        )}
                      </LiquidButton>
                    }
                    {$.isAuthenticated ? (
                      <RouterLink
                        {...ui.props({
                          'data-s-99762d844': '',
                          to: $.dashboardPath,
                          className: 'views-home-view__router-link-3',
                        })}
                      >
                        {
                          <span data-s-99762d844="" className="views-home-view__text-2">
                            {ui.text($.userInitial)}
                          </span>
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-3">
                            {ui.text($.t('home.dashboard'))}
                          </span>
                        }
                        {
                          <svg
                            {...ui.dom({
                              'data-s-99762d844': '',
                              className: 'views-home-view__icon',
                              fill: 'none',
                              viewBox: '0 0 24 24',
                              stroke: 'currentColor',
                              strokeWidth: '2',
                            })}
                          >
                            {
                              <path
                                data-s-99762d844=""
                                strokeLinecap="round"
                                strokeLinejoin="round"
                                d="M4.5 19.5l15-15m0 0H8.25m11.25 0v11.25"
                              />
                            }
                          </svg>
                        }
                      </RouterLink>
                    ) : (
                      <RouterLink
                        {...ui.props({
                          'data-s-99762d844': '',
                          to: '/login',
                          className: $.homeLoginLinkClass,
                        })}
                      >
                        {ui.text($.t('home.login'))}
                      </RouterLink>
                    )}
                  </div>
                }
              </nav>
            }
          </header>
        }
        {
          <main data-s-99762d844="" className="views-home-view__main-2">
            {
              <div data-s-99762d844="" className="views-home-view__panel-16">
                {
                  <div data-s-99762d844="" className="views-home-view__panel-17">
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-18">
                        {
                          <h1 data-s-99762d844="" className="views-home-view__heading-2">
                            {ui.text($.siteName)}
                          </h1>
                        }
                        {
                          <p data-s-99762d844="" className="views-home-view__description-2">
                            {ui.text($.siteSubtitle)}
                          </p>
                        }
                        {
                          <div data-s-99762d844="">
                            {
                              <RouterLink
                                {...ui.props({
                                  'data-s-99762d844': '',
                                  to: $.isAuthenticated ? $.dashboardPath : '/login',
                                  className: 'views-home-view__router-link-5 btn btn-primary',
                                })}
                              >
                                {ui.text(
                                  $.isAuthenticated ? $.t('home.goToDashboard') : $.t('home.getStarted'),
                                )}{' '}
                                {
                                  <Icon
                                    {...ui.props({
                                      'data-s-99762d844': '',
                                      name: 'arrowRight',
                                      size: 'md',
                                      className: 'views-home-view__icon-2',
                                      strokeWidth: 2,
                                    })}
                                  />
                                }
                              </RouterLink>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-19">
                        {
                          <div data-s-99762d844="" className="terminal-container">
                            {
                              <div data-s-99762d844="" className="terminal-window">
                                {
                                  <div data-s-99762d844="" className="terminal-header">
                                    {
                                      <div data-s-99762d844="" className="terminal-buttons">
                                        {<span data-s-99762d844="" className="btn-close" />}
                                        {<span data-s-99762d844="" className="btn-minimize" />}
                                        {<span data-s-99762d844="" className="btn-maximize" />}
                                      </div>
                                    }
                                    {
                                      <span data-s-99762d844="" className="terminal-title">
                                        {'terminal'}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div data-s-99762d844="" className="terminal-body">
                                    {
                                      <div data-s-99762d844="" className="code-line line-1">
                                        {
                                          <span data-s-99762d844="" className="code-prompt">
                                            {'$'}
                                          </span>
                                        }
                                        {
                                          <span data-s-99762d844="" className="code-cmd">
                                            {'curl'}
                                          </span>
                                        }
                                        {
                                          <span data-s-99762d844="" className="code-flag">
                                            {'-X POST'}
                                          </span>
                                        }
                                        {
                                          <span data-s-99762d844="" className="code-url">
                                            {'/v1/messages'}
                                          </span>
                                        }
                                      </div>
                                    }
                                    {
                                      <div data-s-99762d844="" className="code-line line-2">
                                        {
                                          <span data-s-99762d844="" className="code-comment">
                                            {'# Routing to upstream...'}
                                          </span>
                                        }
                                      </div>
                                    }
                                    {
                                      <div data-s-99762d844="" className="code-line line-3">
                                        {
                                          <span data-s-99762d844="" className="code-success">
                                            {'200 OK'}
                                          </span>
                                        }
                                        {
                                          <span data-s-99762d844="" className="code-response">
                                            {'{ "content": "Hello!" }'}
                                          </span>
                                        }
                                      </div>
                                    }
                                    {
                                      <div data-s-99762d844="" className="code-line line-4">
                                        {
                                          <span data-s-99762d844="" className="code-prompt">
                                            {'$'}
                                          </span>
                                        }
                                        {<span data-s-99762d844="" className="views-home-view__text-4" />}
                                      </div>
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div data-s-99762d844="" className="views-home-view__panel-20">
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-21">
                        {
                          <Icon
                            {...ui.props({
                              'data-s-99762d844': '',
                              name: 'swap',
                              size: 'sm',
                              className: 'views-home-view__icon-3',
                            })}
                          />
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-5">
                            {ui.text($.t('home.tags.subscriptionToApi'))}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-21">
                        {
                          <Icon
                            {...ui.props({
                              'data-s-99762d844': '',
                              name: 'shield',
                              size: 'sm',
                              className: 'views-home-view__icon-3',
                            })}
                          />
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-5">
                            {ui.text($.t('home.tags.stickySession'))}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-21">
                        {
                          <Icon
                            {...ui.props({
                              'data-s-99762d844': '',
                              name: 'chart',
                              size: 'sm',
                              className: 'views-home-view__icon-3',
                            })}
                          />
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-5">
                            {ui.text($.t('home.tags.realtimeBilling'))}
                          </span>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div data-s-99762d844="" className="views-home-view__panel-22">
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-23 card-body">
                        {
                          <div data-s-99762d844="" className="views-home-view__panel-24">
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-99762d844': '',
                                  name: 'server',
                                  size: 'lg',
                                  className: 'views-home-view__icon-4',
                                })}
                              />
                            }
                          </div>
                        }
                        {
                          <h3 data-s-99762d844="" className="views-home-view__heading-3">
                            {ui.text($.t('home.features.unifiedGateway'))}
                          </h3>
                        }
                        {
                          <p data-s-99762d844="" className="views-home-view__description-3">
                            {ui.text($.t('home.features.unifiedGatewayDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-23 card-body">
                        {
                          <div data-s-99762d844="" className="views-home-view__panel-25">
                            {
                              <svg
                                {...ui.dom({
                                  'data-s-99762d844': '',
                                  className: 'views-home-view__icon-5',
                                  fill: 'none',
                                  viewBox: '0 0 24 24',
                                  stroke: 'currentColor',
                                  strokeWidth: '1.5',
                                })}
                              >
                                {
                                  <path
                                    data-s-99762d844=""
                                    strokeLinecap="round"
                                    strokeLinejoin="round"
                                    d="M18 18.72a9.094 9.094 0 003.741-.479 3 3 0 00-4.682-2.72m.94 3.198l.001.031c0 .225-.012.447-.037.666A11.944 11.944 0 0112 21c-2.17 0-4.207-.576-5.963-1.584A6.062 6.062 0 016 18.719m12 0a5.971 5.971 0 00-.941-3.197m0 0A5.995 5.995 0 0012 12.75a5.995 5.995 0 00-5.058 2.772m0 0a3 3 0 00-4.681 2.72 8.986 8.986 0 003.74.477m.94-3.197a5.971 5.971 0 00-.94 3.197M15 6.75a3 3 0 11-6 0 3 3 0 016 0zm6 3a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0zm-13.5 0a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0z"
                                  />
                                }
                              </svg>
                            }
                          </div>
                        }
                        {
                          <h3 data-s-99762d844="" className="views-home-view__heading-3">
                            {ui.text($.t('home.features.multiAccount'))}
                          </h3>
                        }
                        {
                          <p data-s-99762d844="" className="views-home-view__description-3">
                            {ui.text($.t('home.features.multiAccountDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-23 card-body">
                        {
                          <div data-s-99762d844="" className="views-home-view__panel-26">
                            {
                              <svg
                                {...ui.dom({
                                  'data-s-99762d844': '',
                                  className: 'views-home-view__icon-5',
                                  fill: 'none',
                                  viewBox: '0 0 24 24',
                                  stroke: 'currentColor',
                                  strokeWidth: '1.5',
                                })}
                              >
                                {
                                  <path
                                    data-s-99762d844=""
                                    strokeLinecap="round"
                                    strokeLinejoin="round"
                                    d="M2.25 18.75a60.07 60.07 0 0115.797 2.101c.727.198 1.453-.342 1.453-1.096V18.75M3.75 4.5v.75A.75.75 0 013 6h-.75m0 0v-.375c0-.621.504-1.125 1.125-1.125H20.25M2.25 6v9m18-10.5v.75c0 .414.336.75.75.75h.75m-1.5-1.5h.375c.621 0 1.125.504 1.125 1.125v9.75c0 .621-.504 1.125-1.125 1.125h-.375m1.5-1.5H21a.75.75 0 00-.75.75v.75m0 0H3.75m0 0h-.375a1.125 1.125 0 01-1.125-1.125V15m1.5 1.5v-.75A.75.75 0 003 15h-.75M15 10.5a3 3 0 11-6 0 3 3 0 016 0zm3 0h.008v.008H18V10.5zm-12 0h.008v.008H6V10.5z"
                                  />
                                }
                              </svg>
                            }
                          </div>
                        }
                        {
                          <h3 data-s-99762d844="" className="views-home-view__heading-3">
                            {ui.text($.t('home.features.balanceQuota'))}
                          </h3>
                        }
                        {
                          <p data-s-99762d844="" className="views-home-view__description-3">
                            {ui.text($.t('home.features.balanceQuotaDesc'))}
                          </p>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div data-s-99762d844="" className="views-home-view__panel-27">
                    {
                      <h2 data-s-99762d844="" className="views-home-view__heading-4">
                        {ui.text($.t('home.providers.title'))}
                      </h2>
                    }
                    {
                      <p data-s-99762d844="" className="views-home-view__description-4">
                        {ui.text($.t('home.providers.description'))}
                      </p>
                    }
                  </div>
                }
                {
                  <div data-s-99762d844="" className="views-home-view__panel-28">
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-29">
                        {
                          <div data-s-99762d844="" className="views-home-view__panel-30">
                            {
                              <span data-s-99762d844="" className="views-home-view__text-6">
                                {'C'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-5">
                            {ui.text($.t('home.providers.claude'))}
                          </span>
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-7">
                            {ui.text($.t('home.providers.supported'))}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-29">
                        {
                          <div data-s-99762d844="" className="views-home-view__panel-31">
                            {
                              <span data-s-99762d844="" className="views-home-view__text-6">
                                {'G'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-5">
                            {'GPT'}
                          </span>
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-7">
                            {ui.text($.t('home.providers.supported'))}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div data-s-99762d844="" className="views-home-view__panel-34">
                        {
                          <div data-s-99762d844="" className="views-home-view__panel-35">
                            {
                              <span data-s-99762d844="" className="views-home-view__text-6">
                                {'+'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-5">
                            {ui.text($.t('home.providers.more'))}
                          </span>
                        }
                        {
                          <span data-s-99762d844="" className="views-home-view__text-8">
                            {ui.text($.t('home.providers.soon'))}
                          </span>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            }
          </main>
        }
        {
          <footer data-s-99762d844="" className="views-home-view__footer-2">
            {
              <div data-s-99762d844="" className="views-home-view__panel-36">
                {
                  <p data-s-99762d844="" className="views-home-view__description-5">
                    {' © '}
                    {ui.text($.currentYear)} {ui.text($.siteName)}
                    {'. '}
                    {ui.text($.t('home.footer.allRightsReserved'))}
                  </p>
                }
                {
                  <div data-s-99762d844="" className="views-home-view__panel-37">
                    {$.docUrl ? (
                      <a
                        {...ui.dom({
                          'data-s-99762d844': '',
                          href: $.docUrl,
                          target: '_blank',
                          rel: 'noopener noreferrer',
                          className: 'views-home-view__link-3',
                        })}
                      >
                        {ui.text($.t('home.docs'))}
                      </a>
                    ) : null}
                    {
                      <a
                        {...ui.dom({
                          'data-s-99762d844': '',
                          href: $.githubUrl,
                          target: '_blank',
                          rel: 'noopener noreferrer',
                          className: 'views-home-view__link-3',
                        })}
                      >
                        {' GitHub '}
                      </a>
                    }
                  </div>
                }
              </div>
            }
          </footer>
        }
      </div>
    )
})
