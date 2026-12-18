import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import gsap from 'gsap'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { useOnboardingStore } from '@/stores/onboarding'
import { inGatewayScope } from '@/router/scope'
import { FeatureFlags, makeSidebarFlag } from '@/utils/featureFlags'
import { resolveSiteBillingMode } from '@/utils/siteBillingMode'
import { sanitizeSvg } from '@/utils/sanitize'
import { sanitizeUrl } from '@/utils/url'
import { getNavigationIndicatorGeometry, setNavigationIndicatorGeometry } from '@/utils/navigationMotion'
import Icon from '@/components/icons/Icon'
import AppNavUserModule from './AppNavUserModule'
import { RouterLink } from '@/router/navigation'
import './AppTopNav.css'

import * as ui from '@/ui/view'

export default ui.view('AppTopNav', [], [], [], (ctx) => {
  interface NavItem {
    path: string
    label: string
    icon: any
    query?: Record<string, string>
    iconSvg?: string
    hideInSimpleMode?: boolean
    exact?: boolean
    featureFlag?: () => boolean | undefined
    badge?: number
  }

  const route = useRoute()
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const onboardingStore = useOnboardingStore()

  const navRootRef = ref<HTMLElement | null>(null)
  const navListRef = ref<HTMLElement | null>(null)
  const activeIndicatorRef = ref<HTMLElement | null>(null)
  let activeIndicatorReady = false
  let navResizeObserver: ResizeObserver | null = null
  const isAdmin = computed(() => authStore.isAdmin)
  const homePath = computed(() => (isAdmin.value ? '/admin/dashboard' : '/dashboard'))
  const siteName = computed(() => appStore.siteName)
  const siteLogo = computed(() =>
    sanitizeUrl(appStore.siteLogo || '', { allowRelative: true, allowDataUrl: true }),
  )

  const flagChannelMonitor = makeSidebarFlag(FeatureFlags.channelMonitor)
  const flagPayment = makeSidebarFlag(FeatureFlags.payment)
  const flagSubscription = makeSidebarFlag(FeatureFlags.subscription)
  const flagAvailableChannels = makeSidebarFlag(FeatureFlags.availableChannels)
  const flagUsageGuide = makeSidebarFlag(FeatureFlags.usageGuide)
  const flagImageWorkbench = makeSidebarFlag(FeatureFlags.imageWorkbench)
  const flagAffiliate = makeSidebarFlag(FeatureFlags.affiliate)
  const purchaseNavLabel = computed(() => {
    switch (resolveSiteBillingMode(appStore.cachedPublicSettings)) {
      case 'recharge_only':
        return t('nav.recharge')
      case 'subscription_only':
        return t('nav.subscribe')
      default:
        return t('nav.buySubscription')
    }
  })
  const supportSummary = ref({ total: 0, unread: 0, featureEnabled: false, loaded: false })
  const flagSupportTickets = () =>
    appStore.cachedPublicSettings?.support_tickets_enabled === true ||
    (supportSummary.value.loaded && (supportSummary.value.featureEnabled || supportSummary.value.total > 0))

  const customMenuItemsForUser = computed(() => {
    const items = appStore.cachedPublicSettings?.custom_menu_items ?? []
    return items.filter((item) => item.visibility === 'user').sort((a, b) => a.sort_order - b.sort_order)
  })

  function applyFeatureFlags(items: NavItem[]): NavItem[] {
    return items.filter((item) => inGatewayScope(item.path) && item.featureFlag?.() !== false)
  }

  function finalizeNav(items: NavItem[]): NavItem[] {
    const visible = applyFeatureFlags(items)
    if (!authStore.isSimpleMode) return visible
    return visible.filter((item) => !item.hideInSimpleMode)
  }

  // 菜单顺序:高频核心(仪表盘/生图/密钥/用量)→ 账务闭环(购买/订阅/订单/兑换)
  // → 渠道信息(可用渠道/渠道状态)→ 其他(推广/自定义),同类相邻。
  function buildSelfNavItems(withDashboard: boolean): NavItem[] {
    const items: NavItem[] = []
    if (withDashboard) {
      items.push(
        { path: '/dashboard', label: t('nav.dashboard'), icon: 'home' },
        {
          path: '/image-workbench',
          label: t('nav.imageWorkbench'),
          icon: 'photo',
          hideInSimpleMode: true,
          featureFlag: flagImageWorkbench,
        },
      )
    } else {
      items.push(
        { path: '/keys', label: t('nav.apiKeys'), icon: 'key' },
        {
          path: '/image-workbench',
          label: t('nav.imageWorkbench'),
          icon: 'photo',
          hideInSimpleMode: true,
          featureFlag: flagImageWorkbench,
        },
      )
    }
    items.push(
      ...(withDashboard ? [{ path: '/keys', label: t('nav.apiKeys'), icon: 'key' }] : []),
      { path: '/usage', label: t('nav.usage'), icon: 'chart', hideInSimpleMode: true },
      {
        path: '/usage-guide',
        label: t('nav.usageGuide'),
        icon: 'document',
        hideInSimpleMode: true,
        featureFlag: flagUsageGuide,
      },
      {
        path: '/purchase',
        label: purchaseNavLabel.value,
        icon: 'dollar',
        hideInSimpleMode: true,
        featureFlag: flagPayment,
      },
      {
        path: '/subscriptions',
        label: t('nav.mySubscriptions'),
        icon: 'creditCard',
        hideInSimpleMode: true,
        featureFlag: flagSubscription,
      },
      {
        path: '/orders',
        label: t('nav.myOrders'),
        icon: 'document',
        hideInSimpleMode: true,
        featureFlag: flagPayment,
      },
      {
        path: '/tickets',
        label: t('nav.supportTickets'),
        icon: 'clipboard',
        hideInSimpleMode: true,
        featureFlag: flagSupportTickets,
        badge: supportSummary.value.unread,
      },
      { path: '/redeem', label: t('nav.redeem'), icon: 'gift', hideInSimpleMode: true },
      {
        path: '/available-channels',
        label: t('nav.availableChannels'),
        icon: 'server',
        hideInSimpleMode: true,
        featureFlag: flagAvailableChannels,
      },
      { path: '/monitor', label: t('nav.channelStatus'), icon: 'chartBar', featureFlag: flagChannelMonitor },
      {
        path: '/affiliate',
        label: t('nav.affiliate'),
        icon: 'users',
        hideInSimpleMode: true,
        featureFlag: flagAffiliate,
      },
      { path: '/profile', label: t('nav.profile'), icon: 'user' },
      ...customMenuItemsForUser.value.map((item): NavItem => ({
        path: `/custom/${item.id}`,
        label: item.label,
        icon: 'grid',
        iconSvg: item.icon_svg,
      })),
    )
    return items
  }

  const userNavItems = computed((): NavItem[] =>
    finalizeNav(buildSelfNavItems(true)).filter((item) => item.path !== '/profile'),
  )

  const visibleNavItems = computed(() => {
    if (appStore.backendModeEnabled && !isAdmin.value) return []
    return userNavItems.value
  })

  function isItemActive(item: NavItem): boolean {
    if (item.exact) return route.path === item.path
    return route.path === item.path || route.path.startsWith(`${item.path}/`)
  }

  function handleMenuItemClick(path: string): void {
    const selector = path === '/keys' ? '[data-tour="sidebar-my-keys"]' : undefined
    if (selector && onboardingStore.isCurrentStep(selector)) {
      onboardingStore.nextStep(500)
    }
  }

  function scrollActiveItemIntoView(): void {
    window.requestAnimationFrame(() => {
      navRootRef.value
        ?.querySelector<HTMLElement>('.app-top-nav-item-active')
        ?.scrollIntoView({ behavior: 'smooth', block: 'nearest', inline: 'center' })
    })
  }

  function getTopNavigationGeometry(target: HTMLElement) {
    const list = navListRef.value
    if (!list) return null
    const listRect = list.getBoundingClientRect()
    const targetRect = target.getBoundingClientRect()
    return {
      x: targetRect.left - listRect.left,
      y: targetRect.top - listRect.top,
      width: targetRect.width,
      height: targetRect.height,
    }
  }

  function primeActiveIndicator(event: PointerEvent): void {
    if (event.button !== 0) return
    const target = (event.target as HTMLElement | null)?.closest<HTMLElement>('.app-top-nav-item')
    const indicator = activeIndicatorRef.value
    const geometry = target ? getTopNavigationGeometry(target) : null
    if (!indicator || !geometry) return

    const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    gsap.to(indicator, {
      ...geometry,
      opacity: 1,
      duration: reduceMotion ? 0 : 0.42,
      ease: 'power3.out',
      overwrite: 'auto',
    })
    activeIndicatorReady = true
  }

  function persistCurrentActiveIndicatorGeometry(): void {
    const list = navListRef.value
    const indicator = activeIndicatorRef.value
    if (!list || !indicator || !activeIndicatorReady) return
    const geometry = getTopNavigationGeometry(indicator)
    if (geometry) setNavigationIndicatorGeometry('top-navigation', geometry)
  }

  function updateActiveIndicator(animate = true): void {
    void nextTick(() => {
      window.requestAnimationFrame(() => {
        const list = navListRef.value
        const indicator = activeIndicatorRef.value
        const activeItem = list?.querySelector<HTMLElement>('.app-top-nav-item-active')
        if (!list || !indicator || !activeItem) {
          if (indicator) gsap.set(indicator, { opacity: 0 })
          return
        }

        const listRect = list.getBoundingClientRect()
        const itemRect = activeItem.getBoundingClientRect()
        const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches
        const nextGeometry = {
          x: itemRect.left - listRect.left,
          y: itemRect.top - listRect.top,
          width: itemRect.width,
          height: itemRect.height,
        }

        if (!activeIndicatorReady && animate && !reduceMotion) {
          const previousGeometry = getNavigationIndicatorGeometry('top-navigation')
          if (previousGeometry) {
            gsap.set(indicator, { ...previousGeometry, opacity: 1 })
            activeIndicatorReady = true
          }
        }
        const duration = animate && activeIndicatorReady && !reduceMotion ? 0.42 : 0

        gsap.to(indicator, {
          ...nextGeometry,
          opacity: 1,
          duration,
          ease: 'power3.out',
          overwrite: 'auto',
        })
        setNavigationIndicatorGeometry('top-navigation', nextGeometry)
        activeIndicatorReady = true
      })
    })
  }

  watch(
    () => [route.fullPath, visibleNavItems.value.map((item) => item.path).join('|')],
    () => {
      scrollActiveItemIntoView()
      updateActiveIndicator()
    },
    { flush: 'post' },
  )

  onMounted(() => {
    scrollActiveItemIntoView()
    updateActiveIndicator()
    if (typeof ResizeObserver !== 'undefined') {
      navResizeObserver = new ResizeObserver(() => updateActiveIndicator())
      if (navListRef.value) navResizeObserver.observe(navListRef.value)
    }
    window.addEventListener('resize', updateActiveIndicatorOnResize)
  })

  function updateActiveIndicatorOnResize(): void {
    updateActiveIndicator(false)
  }

  onBeforeUnmount(() => {
    window.removeEventListener('resize', updateActiveIndicatorOnResize)
    navResizeObserver?.disconnect()
    persistCurrentActiveIndicatorGeometry()
    if (activeIndicatorRef.value) gsap.killTweensOf(activeIndicatorRef.value)
  })

  const $ = ui.bindings({
    t,
    homePath,
    siteName,
    siteLogo,
    appStore,
    isAdmin,
    primeActiveIndicator,
    visibleNavItems,
    isItemActive,
    handleMenuItemClick,
    sanitizeSvg,
    authStore,
  })
  return () => (
    <div data-s-d73553cf5="" className="app-top-nav-wrap">
      {
        <nav
          {...ui.dom({
            'data-s-d73553cf5': '',
            ref: ctx.attach('navRootRef', navRootRef),
            className: 'app-top-nav-shell',
            'aria-label': $.t('common.primaryNavigation'),
          })}
        >
          {
            <RouterLink
              {...ui.props({
                'data-s-d73553cf5': '',
                to: $.homePath,
                className: 'app-top-nav-brand',
                title: $.siteName,
                'aria-label': $.siteName,
              })}
            >
              {
                <img
                  {...ui.dom({
                    'data-s-d73553cf5': '',
                    src: $.siteLogo || '/logo.svg',
                    alt: '',
                    className: 'app-top-nav__logo',
                  })}
                />
              }
            </RouterLink>
          }
          {$.isAdmin ? (
            <button
              {...ui.dom({
                'data-s-d73553cf5': '',
                type: 'button',
                className: 'app-top-nav-menu-toggle',
                title: $.t('common.toggleMenu'),
                'aria-label': $.t('common.toggleMenu'),
                'aria-expanded': $.appStore.mobileOpen,
                'aria-controls': 'admin-sidebar',
                onClick: () => {
                  $.appStore.toggleMobileSidebar()
                },
              })}
            >
              {<Icon {...ui.props({ 'data-s-d73553cf5': '', name: 'menu', size: 'md' })} />}
            </button>
          ) : null}
          {
            <div data-s-d73553cf5="" className="app-top-nav-scroll">
              {
                <div
                  {...ui.dom({
                    'data-s-d73553cf5': '',
                    ref: ctx.attach('navListRef', navListRef),
                    className: 'app-top-nav-list',
                    onPointerDown: $.primeActiveIndicator,
                  })}
                >
                  {
                    <span
                      {...ui.dom({
                        'data-s-d73553cf5': '',
                        ref: ctx.attach('activeIndicatorRef', activeIndicatorRef),
                        className: 'app-top-nav-active-indicator',
                        'aria-hidden': 'true',
                      })}
                    />
                  }
                  {ui.list($.visibleNavItems, (item) => (
                    <RouterLink
                      key={item.path}
                      {...ui.props({
                        'data-s-d73553cf5': '',
                        to: {
                          path: item.path,
                          query: item.query,
                        },
                        className: ['app-top-nav-item', $.isItemActive(item) && 'app-top-nav-item-active'],
                        'aria-current': $.isItemActive(item) ? 'page' : undefined,
                        'data-tour': item.path === '/keys' ? 'sidebar-my-keys' : undefined,
                        onClick: () => {
                          $.handleMenuItemClick(item.path)
                        },
                      })}
                    >
                      {item.iconSvg ? (
                        <span
                          {...ui.dom({
                            'data-s-d73553cf5': '',
                            className: 'app-top-nav-custom-icon',
                            dangerouslySetInnerHTML: { __html: $.sanitizeSvg(item.iconSvg) },
                          })}
                        />
                      ) : (
                        <Icon
                          {...ui.props({
                            'data-s-d73553cf5': '',
                            name: item.icon,
                            size: 'sm',
                            className: 'app-top-nav-icon',
                          })}
                        />
                      )}
                      {
                        <span data-s-d73553cf5="" className="app-top-nav-label">
                          {ui.text(item.label)}
                        </span>
                      }
                      {item.badge ? (
                        <span data-s-d73553cf5="" className="app-top-nav-badge">
                          {ui.text(item.badge > 99 ? '99+' : item.badge)}
                        </span>
                      ) : null}
                    </RouterLink>
                  ))}
                </div>
              }
            </div>
          }
          {$.authStore.user ? (
            <div data-s-d73553cf5="" className="app-top-nav-user">
              {<AppNavUserModule {...ui.props({ 'data-s-d73553cf5': '' })} />}
            </div>
          ) : null}
        </nav>
      }
    </div>
  )
})
