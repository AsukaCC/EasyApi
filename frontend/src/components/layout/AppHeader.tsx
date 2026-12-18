import { LiquidButton } from '@/components/liquid'
import { ref, computed, onMounted, onBeforeUnmount } from '@/ui/state'
import { useRouter, useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { useAppStore, useAuthStore, useOnboardingStore } from '@/stores'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import LocaleSwitcher from '@/components/common/LocaleSwitcher'
import SubscriptionProgressMini from '@/components/common/SubscriptionProgressMini'
import Icon from '@/components/icons/Icon'
import { sanitizeUrl } from '@/utils/url'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import { formatPoints } from '@/utils/format'
import { FeatureFlags, isFeatureFlagEnabled } from '@/utils/featureFlags'
import { resolveRouteMetaKeys } from '@/router/title'
import { resolveSiteBillingMode } from '@/utils/siteBillingMode'
import { RouterLink } from '@/router/navigation'
import './AppHeader.css'

import * as ui from '@/ui/view'

export default ui.view('AppHeader', [], [], [], (ctx) => {
  const router = useRouter()
  const route = useRoute()
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const adminSettingsStore = useAdminSettingsStore()
  const onboardingStore = useOnboardingStore()

  const user = computed(() => authStore.user)
  const dropdownOpen = ref(false)
  const dropdownRef = ref<HTMLElement | null>(null)
  const triggerRef = ref<HTMLButtonElement | null>(null)
  const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, dropdownOpen, {
    maxWidth: 224,
    maxHeightRatio: 0.85,
    minComfortableHeight: 220,
  })
  const contactInfo = computed(() => appStore.contactInfo)
  const docUrl = computed(() => sanitizeUrl(appStore.docUrl))
  const siteName = computed(() => appStore.siteName)
  const siteLogo = computed(() =>
    sanitizeUrl(appStore.siteLogo || '', { allowRelative: true, allowDataUrl: true }),
  )
  const homePath = computed(() => (authStore.isAdmin ? '/admin/dashboard' : '/dashboard'))
  const isDark = ref(document.documentElement.classList.contains('dark'))
  const avatarUrl = computed(() => user.value?.avatar_url?.trim() || '')
  const availableBalance = computed(
    () => Number(user.value?.available_balance ?? 0) - Number(user.value?.overdraft_amount ?? 0),
  )

  // 只在标准模式的管理员下显示新手引导按钮
  const showOnboardingButton = computed(() => {
    return !authStore.isSimpleMode && user.value?.role === 'admin'
  })

  const userInitials = computed(() => {
    if (!user.value) return ''
    // Prefer username, fallback to email
    if (user.value.username) {
      return user.value.username.substring(0, 2).toUpperCase()
    }
    if (user.value.email) {
      // Get the part before @ and take first 2 chars
      const localPart = user.value.email.split('@')[0]
      return localPart.substring(0, 2).toUpperCase()
    }
    return ''
  })

  const displayName = computed(() => {
    if (!user.value) return ''
    return user.value.username || user.value.email?.split('@')[0] || ''
  })

  // 订阅功能关闭时不挂载顶栏订阅徽章（组件 onMounted 会拉取订阅接口）。
  const subscriptionFeatureEnabled = computed(() => isFeatureFlagEnabled(FeatureFlags.subscription))

  // /purchase 的标题/描述随站点计费模式切换，与 document.title 共用同一解析。
  const routeMetaKeys = computed(() =>
    resolveRouteMetaKeys(route, {
      billingMode: resolveSiteBillingMode(appStore.cachedPublicSettings),
    }),
  )

  const pageTitle = computed(() => {
    // For custom pages, use the menu item's label instead of generic "自定义页面"
    if (route.name === 'CustomPage') {
      const id = route.params.id as string
      const publicItems = appStore.cachedPublicSettings?.custom_menu_items ?? []
      const menuItem =
        publicItems.find((item) => item.id === id) ??
        (authStore.isAdmin ? adminSettingsStore.customMenuItems.find((item) => item.id === id) : undefined)
      if (menuItem?.label) return menuItem.label
    }
    const titleKey = routeMetaKeys.value.titleKey
    if (titleKey) {
      return t(titleKey)
    }
    return (route.meta.title as string) || ''
  })

  const pageDescription = computed(() => {
    const descKey = routeMetaKeys.value.descriptionKey
    if (descKey) {
      return t(descKey)
    }
    return (route.meta.description as string) || ''
  })

  function toggleTheme() {
    isDark.value = !isDark.value
    document.documentElement.classList.toggle('dark', isDark.value)
    localStorage.setItem('theme', isDark.value ? 'dark' : 'light')
  }

  function toggleDropdown() {
    dropdownOpen.value = !dropdownOpen.value
  }

  function closeDropdown() {
    dropdownOpen.value = false
  }

  async function handleLogout() {
    closeDropdown()
    try {
      await authStore.logout()
    } catch (error) {
      // Ignore logout errors - still redirect to login
      console.error('Logout error:', error)
    }
    await router.push('/login')
  }

  function handleReplayGuide() {
    closeDropdown()
    onboardingStore.replay()
  }

  function handleClickOutside(event: MouseEvent) {
    const target = event.target as Node
    if (dropdownRef.value?.contains(target) || panelRef.value?.contains(target)) return
    closeDropdown()
  }

  onMounted(() => {
    document.addEventListener('click', handleClickOutside)
  })

  onBeforeUnmount(() => {
    document.removeEventListener('click', handleClickOutside)
  })

  const $ = ui.bindings({
    homePath,
    siteName,
    siteLogo,
    pageTitle,
    pageDescription,
    docUrl,
    t,
    isDark,
    toggleTheme,
    user,
    subscriptionFeatureEnabled,
    formatPoints,
    availableBalance,
    toggleDropdown,
    avatarUrl,
    displayName,
    userInitials,
    panelStyle,
    closeDropdown,
    authStore,
    contactInfo,
    handleReplayGuide,
    showOnboardingButton,
    handleLogout,
    dropdownOpen,
  })
  return () => (
    <header data-s-9931db9f9="" className="components-layout-app-header__header glass">
      {
        <div data-s-9931db9f9="" className="components-layout-app-header__panel">
          {
            <div data-s-9931db9f9="" className="components-layout-app-header__panel-2">
              {
                <RouterLink
                  {...ui.props({
                    'data-s-9931db9f9': '',
                    to: $.homePath,
                    className: 'components-layout-app-header__router-link',
                    'aria-label': $.siteName,
                  })}
                >
                  {
                    <span data-s-9931db9f9="" className="components-layout-app-header__text">
                      {
                        <img
                          {...ui.dom({
                            'data-s-9931db9f9': '',
                            src: $.siteLogo || '/logo.svg',
                            alt: 'Logo',
                            className: 'components-layout-app-header__image',
                          })}
                        />
                      }
                    </span>
                  }
                  {
                    <span data-s-9931db9f9="" className="components-layout-app-header__text-2">
                      {ui.text($.siteName)}
                    </span>
                  }
                </RouterLink>
              }
              {
                <div data-s-9931db9f9="" className="components-layout-app-header__panel-3">
                  {
                    <h1 data-s-9931db9f9="" className="components-layout-app-header__heading">
                      {ui.text($.pageTitle)}
                    </h1>
                  }
                  {$.pageDescription ? (
                    <p data-s-9931db9f9="" className="components-layout-app-header__description">
                      {ui.text($.pageDescription)}
                    </p>
                  ) : null}
                </div>
              }
            </div>
          }
          {
            <div data-s-9931db9f9="" className="components-layout-app-header__panel-4">
              {$.docUrl ? (
                <a
                  {...ui.dom({
                    'data-s-9931db9f9': '',
                    href: $.docUrl,
                    target: '_blank',
                    rel: 'noopener noreferrer',
                    className: 'components-layout-app-header__link',
                  })}
                >
                  {<Icon {...ui.props({ 'data-s-9931db9f9': '', name: 'book', size: 'sm' })} />}
                  {
                    <span data-s-9931db9f9="" className="components-layout-app-header__text-3">
                      {ui.text($.t('nav.docs'))}
                    </span>
                  }
                </a>
              ) : null}
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-9931db9f9': '',
                    variant: 'ghost',
                    type: 'button',
                    className: 'btn-ghost btn-icon',
                    title: $.isDark ? $.t('nav.lightMode') : $.t('nav.darkMode'),
                    'aria-label': $.isDark ? $.t('nav.lightMode') : $.t('nav.darkMode'),
                    onClick: $.toggleTheme,
                  })}
                >
                  {
                    <Icon
                      {...ui.props({ 'data-s-9931db9f9': '', name: $.isDark ? 'sun' : 'moon', size: 'sm' })}
                    />
                  }
                </LiquidButton>
              }
              {<LocaleSwitcher {...ui.props({ 'data-s-9931db9f9': '' })} />}
              {$.user && $.subscriptionFeatureEnabled ? (
                <SubscriptionProgressMini {...ui.props({ 'data-s-9931db9f9': '' })} />
              ) : null}
              {$.user ? (
                <div data-s-9931db9f9="" className="components-layout-app-header__panel-5">
                  {
                    <svg
                      {...ui.dom({
                        'data-s-9931db9f9': '',
                        className: 'components-layout-app-header__icon',
                        fill: 'none',
                        viewBox: '0 0 24 24',
                        stroke: 'currentColor',
                        strokeWidth: '1.5',
                      })}
                    >
                      {
                        <path
                          data-s-9931db9f9=""
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          d="M2.25 18.75a60.07 60.07 0 0115.797 2.101c.727.198 1.453-.342 1.453-1.096V18.75M3.75 4.5v.75A.75.75 0 013 6h-.75m0 0v-.375c0-.621.504-1.125 1.125-1.125H20.25M2.25 6v9m18-10.5v.75c0 .414.336.75.75.75h.75m-1.5-1.5h.375c.621 0 1.125.504 1.125 1.125v9.75c0 .621-.504 1.125-1.125 1.125h-.375m1.5-1.5H21a.75.75 0 00-.75.75v.75m0 0H3.75m0 0h-.375a1.125 1.125 0 01-1.125-1.125V15m1.5 1.5v-.75A.75.75 0 003 15h-.75M15 10.5a3 3 0 11-6 0 3 3 0 016 0zm3 0h.008v.008H18V10.5zm-12 0h.008v.008H6V10.5z"
                        />
                      }
                    </svg>
                  }
                  {
                    <span data-s-9931db9f9="" className="components-layout-app-header__text-4">
                      {ui.text($.formatPoints($.availableBalance))}
                    </span>
                  }
                </div>
              ) : null}
              {$.user ? (
                <div
                  {...ui.dom({
                    'data-s-9931db9f9': '',
                    className: 'components-layout-app-header__panel-10',
                    ref: ctx.attach('dropdownRef', dropdownRef),
                  })}
                >
                  {
                    <button
                      {...ui.dom({
                        'data-s-9931db9f9': '',
                        ref: ctx.attach('triggerRef', triggerRef),
                        onClick: $.toggleDropdown,
                        className: 'components-layout-app-header__action',
                        'aria-label': $.t('common.userMenu'),
                      })}
                    >
                      {
                        <div data-s-9931db9f9="" className="components-layout-app-header__panel-11">
                          {$.avatarUrl ? (
                            <img
                              {...ui.dom({
                                'data-s-9931db9f9': '',
                                src: $.avatarUrl,
                                alt: $.displayName,
                                className: 'components-layout-app-header__image-2',
                              })}
                            />
                          ) : (
                            <span data-s-9931db9f9="">{ui.text($.userInitials)}</span>
                          )}
                        </div>
                      }
                      {
                        <div data-s-9931db9f9="" className="components-layout-app-header__panel-12">
                          {
                            <div data-s-9931db9f9="" className="components-layout-app-header__panel-13">
                              {ui.text($.displayName)}
                            </div>
                          }
                          {
                            <div data-s-9931db9f9="" className="components-layout-app-header__description">
                              {ui.text($.t('admin.users.roles.' + $.user.role))}
                            </div>
                          }
                        </div>
                      }
                      {
                        <Icon
                          {...ui.props({
                            'data-s-9931db9f9': '',
                            name: 'chevronDown',
                            size: 'sm',
                            className: 'components-layout-app-header__icon-2',
                          })}
                        />
                      }
                    </button>
                  }
                  {
                    <ui.Portal {...ui.props({ 'data-s-9931db9f9': '', to: 'body' })}>
                      {
                        <ui.Transition {...ui.props({ 'data-s-9931db9f9': '', name: 'dropdown' })}>
                          {$.dropdownOpen ? (
                            <div
                              {...ui.dom({
                                'data-s-9931db9f9': '',
                                ref: ctx.attach('panelRef', panelRef),
                                className: 'components-layout-app-header__panel-14 dropdown',
                                style: $.panelStyle,
                                onClick: ui.event(['stop'], () => {}),
                              })}
                            >
                              {
                                <div data-s-9931db9f9="" className="components-layout-app-header__panel-15">
                                  {
                                    <div
                                      data-s-9931db9f9=""
                                      className="components-layout-app-header__panel-13"
                                    >
                                      {ui.text($.displayName)}
                                    </div>
                                  }
                                  {
                                    <div
                                      data-s-9931db9f9=""
                                      className="components-layout-app-header__description"
                                    >
                                      {ui.text($.user.email)}
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-9931db9f9="" className="components-layout-app-header__panel-16">
                                  {
                                    <div
                                      data-s-9931db9f9=""
                                      className="components-layout-app-header__description"
                                    >
                                      {ui.text($.t('common.balance'))}
                                    </div>
                                  }
                                  {
                                    <div
                                      data-s-9931db9f9=""
                                      className="components-layout-app-header__panel-17"
                                    >
                                      {ui.text($.formatPoints($.availableBalance))}
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-9931db9f9="" className="components-layout-app-header__panel-19">
                                  {
                                    <RouterLink
                                      {...ui.props({
                                        'data-s-9931db9f9': '',
                                        to: '/profile',
                                        onClick: $.closeDropdown,
                                        className: 'dropdown-item',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-9931db9f9': '', name: 'user', size: 'sm' })}
                                        />
                                      }{' '}
                                      {ui.text($.t('nav.profile'))}
                                    </RouterLink>
                                  }
                                  {
                                    <RouterLink
                                      {...ui.props({
                                        'data-s-9931db9f9': '',
                                        to: '/keys',
                                        onClick: $.closeDropdown,
                                        className: 'dropdown-item',
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-9931db9f9': '', name: 'key', size: 'sm' })}
                                        />
                                      }{' '}
                                      {ui.text($.t('nav.apiKeys'))}
                                    </RouterLink>
                                  }
                                  {$.authStore.isAdmin ? (
                                    <a
                                      {...ui.dom({
                                        'data-s-9931db9f9': '',
                                        href: 'https://github.com/AsukaCC/EasySub2api',
                                        target: '_blank',
                                        rel: 'noopener noreferrer',
                                        onClick: $.closeDropdown,
                                        className: 'dropdown-item',
                                      })}
                                    >
                                      {
                                        <svg
                                          data-s-9931db9f9=""
                                          className="components-layout-app-header__icon-3"
                                          fill="currentColor"
                                          viewBox="0 0 24 24"
                                        >
                                          {
                                            <path
                                              {...ui.dom({
                                                'data-s-9931db9f9': '',
                                                fillRule: 'evenodd',
                                                clipRule: 'evenodd',
                                                d: 'M12 2C6.477 2 2 6.477 2 12c0 4.42 2.865 8.17 6.839 9.49.5.092.682-.217.682-.482 0-.237-.008-.866-.013-1.7-2.782.604-3.369-1.34-3.369-1.34-.454-1.156-1.11-1.464-1.11-1.464-.908-.62.069-.608.069-.608 1.003.07 1.531 1.03 1.531 1.03.892 1.529 2.341 1.087 2.91.831.092-.646.35-1.086.636-1.336-2.22-.253-4.555-1.11-4.555-4.943 0-1.091.39-1.984 1.029-2.683-.103-.253-.446-1.27.098-2.647 0 0 .84-.269 2.75 1.025A9.578 9.578 0 0112 6.836c.85.004 1.705.114 2.504.336 1.909-1.294 2.747-1.025 2.747-1.025.546 1.377.203 2.394.1 2.647.64.699 1.028 1.592 1.028 2.683 0 3.842-2.339 4.687-4.566 4.935.359.309.678.919.678 1.852 0 1.336-.012 2.415-.012 2.743 0 .267.18.578.688.48C19.138 20.167 22 16.418 22 12c0-5.523-4.477-10-10-10z',
                                              })}
                                            />
                                          }
                                        </svg>
                                      }{' '}
                                      {ui.text($.t('nav.github'))}
                                    </a>
                                  ) : null}
                                </div>
                              }
                              {$.contactInfo ? (
                                <div data-s-9931db9f9="" className="components-layout-app-header__panel-20">
                                  {
                                    <div
                                      data-s-9931db9f9=""
                                      className="components-layout-app-header__panel-21"
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-9931db9f9': '',
                                            className: 'components-layout-app-header__icon-4',
                                            fill: 'none',
                                            viewBox: '0 0 24 24',
                                            stroke: 'currentColor',
                                            strokeWidth: '1.5',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-9931db9f9=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M20.25 8.511c.884.284 1.5 1.128 1.5 2.097v4.286c0 1.136-.847 2.1-1.98 2.193-.34.027-.68.052-1.02.072v3.091l-3-3c-1.354 0-2.694-.055-4.02-.163a2.115 2.115 0 01-.825-.242m9.345-8.334a2.126 2.126 0 00-.476-.095 48.64 48.64 0 00-8.048 0c-1.131.094-1.976 1.057-1.976 2.192v4.286c0 .837.46 1.58 1.155 1.951m9.345-8.334V6.637c0-1.621-1.152-3.026-2.76-3.235A48.455 48.455 0 0011.25 3c-2.115 0-4.198.137-6.24.402-1.608.209-2.76 1.614-2.76 3.235v6.226c0 1.621 1.152 3.026 2.76 3.235.577.075 1.157.14 1.74.194V21l4.155-4.155"
                                            />
                                          }
                                        </svg>
                                      }
                                      {
                                        <span data-s-9931db9f9="">
                                          {ui.text($.t('common.contactSupport'))}
                                          {':'}
                                        </span>
                                      }
                                      {
                                        <span
                                          data-s-9931db9f9=""
                                          className="components-layout-app-header__text-10"
                                        >
                                          {ui.text($.contactInfo)}
                                        </span>
                                      }
                                    </div>
                                  }
                                </div>
                              ) : null}
                              {$.showOnboardingButton ? (
                                <div data-s-9931db9f9="" className="components-layout-app-header__panel-22">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-9931db9f9': '',
                                        variant: 'ghost',
                                        onClick: $.handleReplayGuide,
                                        className: 'components-layout-app-header__action-2 dropdown-item',
                                      })}
                                    >
                                      {
                                        <svg
                                          data-s-9931db9f9=""
                                          className="components-layout-app-header__icon-3"
                                          fill="currentColor"
                                          viewBox="0 0 24 24"
                                        >
                                          {
                                            <path
                                              data-s-9931db9f9=""
                                              d="M12 2a10 10 0 100 20 10 10 0 000-20zm0 14a1 1 0 110 2 1 1 0 010-2zm1.07-7.75c0-.6-.49-1.25-1.32-1.25-.7 0-1.22.4-1.43 1.02a1 1 0 11-1.9-.62A3.41 3.41 0 0111.8 5c2.02 0 3.25 1.4 3.25 2.9 0 2-1.83 2.55-2.43 3.12-.43.4-.47.75-.47 1.23a1 1 0 01-2 0c0-1 .16-1.82 1.1-2.7.69-.64 1.82-1.05 1.82-2.06z"
                                            />
                                          }
                                        </svg>
                                      }{' '}
                                      {ui.text(ui.translate('onboarding.restartTour'))}
                                    </LiquidButton>
                                  }
                                </div>
                              ) : null}
                              {
                                <div data-s-9931db9f9="" className="components-layout-app-header__panel-22">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-9931db9f9': '',
                                        variant: 'ghost',
                                        onClick: $.handleLogout,
                                        className: 'components-layout-app-header__action-3 dropdown-item',
                                      })}
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-9931db9f9': '',
                                            className: 'components-layout-app-header__icon-3',
                                            fill: 'none',
                                            viewBox: '0 0 24 24',
                                            stroke: 'currentColor',
                                            strokeWidth: '1.5',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-9931db9f9=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M15.75 9V5.25A2.25 2.25 0 0013.5 3h-6a2.25 2.25 0 00-2.25 2.25v13.5A2.25 2.25 0 007.5 21h6a2.25 2.25 0 002.25-2.25V15M12 9l-3 3m0 0l3 3m-3-3h12.75"
                                            />
                                          }
                                        </svg>
                                      }{' '}
                                      {ui.text($.t('nav.logout'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </div>
                          ) : null}
                        </ui.Transition>
                      }
                    </ui.Portal>
                  }
                </div>
              ) : null}
            </div>
          }
        </div>
      }
    </header>
  )
})
