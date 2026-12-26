import { gatewayAliases, gatewayPaths } from '@/router/gateway'
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

type NavigationGuard = (
  to: Record<string, any>,
  from: Record<string, any>,
  next: ReturnType<typeof vi.fn>
) => Promise<void>

const routerHarness = vi.hoisted(() => ({
  guard: null as NavigationGuard | null,
  paths: [] as string[],
  routes: [] as { path: string; redirect?: string; redirectQuery?: Record<string, string>; omitQueryOnRedirect?: readonly string[]; meta?: Record<string, unknown> }[],
}))

const authStore = vi.hoisted(() => ({
  checkAuth: vi.fn(),
  refreshUser: vi.fn(),
  isAuthenticated: true,
  isAdmin: false,
  isSimpleMode: false,
  hasPendingAuthSession: false,
}))

const appStore = vi.hoisted(() => ({
  siteName: 'EasySub2api',
  backendModeEnabled: false,
  publicSettingsLoaded: false,
  cachedPublicSettings: null as null | {
    payment_enabled?: boolean
    affiliate_enabled?: boolean
    available_channels_enabled?: boolean
    risk_control_enabled?: boolean
    subscription_enabled?: boolean
    payment_balance_disabled?: boolean
    site_billing_mode?: string
    custom_menu_items?: []
  },
  fetchPublicSettings: vi.fn(),
}))

vi.mock('@/router/navigation', () => ({
  createNavigation: vi.fn((routes: { path: string }[]) => {
    routerHarness.routes = routes
    routerHarness.paths = routes.map(({ path }) => path)
    return {
      beforeEach: vi.fn((guard: NavigationGuard) => {
        routerHarness.guard = guard
      }),
      afterEach: vi.fn(),
      onError: vi.fn(),
    }
  }),
}))

vi.mock('@/stores/auth', () => ({
  useAuthStore: () => authStore,
}))

vi.mock('@/stores/app', () => ({
  useAppStore: () => appStore,
}))

vi.mock('@/stores/adminSettings', () => ({
  useAdminSettingsStore: () => ({ customMenuItems: [] }),
}))

vi.mock('@/composables/useNavigationLoading', () => ({
  useNavigationLoadingState: () => ({
    startNavigation: vi.fn(),
    endNavigation: vi.fn(),
    isLoading: { value: false },
  }),
}))

vi.mock('@/composables/useRoutePrefetch', () => ({
  useRoutePrefetch: () => ({
    triggerPrefetch: vi.fn(),
    cancelPendingPrefetch: vi.fn(),
    resetPrefetchState: vi.fn(),
  }),
}))

function createDeferred<T>() {
  let resolve!: (value: T | PromiseLike<T>) => void
  const promise = new Promise<T>((resolvePromise) => {
    resolve = resolvePromise
  })
  return { promise, resolve }
}

function runGuard(meta: Record<string, unknown>, path: string) {
  if (!routerHarness.guard) {
    throw new Error('router guard was not registered')
  }

  const next = vi.fn()
  const navigation = routerHarness.guard(
    {
      path,
      fullPath: path,
      name: 'FeatureRoute',
      params: {},
      meta: { requiresAuth: true, ...meta },
    },
    {},
    next
  )
  return { navigation, next }
}

describe('feature route guard', () => {
  beforeAll(async () => {
    await import('@/router')
  })

  it('keeps unrelated routes when removing user and admin subscriptions', () => {
    expect(routerHarness.paths).not.toContain('/subscriptions')
    expect(routerHarness.paths).not.toContain('/admin/subscriptions')
    expect(routerHarness.paths).not.toContain('/monitor')
    expect(routerHarness.paths).toEqual(expect.arrayContaining([
      '/admin/channels/monitor', '/admin/channels/monitor/settings', '/admin/channels/pricing',
      '/purchase', '/affiliate',
    ]))
  })

  beforeEach(() => {
    authStore.isAuthenticated = true
    authStore.isAdmin = false
    authStore.isSimpleMode = false
    authStore.refreshUser.mockReset().mockResolvedValue({ has_available_channels: true })
    appStore.publicSettingsLoaded = false
    appStore.cachedPublicSettings = null
    appStore.fetchPublicSettings.mockReset()
  })

  it('routes retired admin usage links to traffic and keeps personal usage separate', () => {
    const path = (address: string) => routerHarness.routes.find(route => route.path === address)
    for (const [address, scope] of [
      ['/admin/usage', 'all'], ['/admin/usage/users', 'regular'], ['/admin/usage/admin', 'admin'],
      ['/admin/accounts/usage', 'regular'], ['/admin/accounts/admin-usage', 'admin'],
    ]) {
      expect(path(address)).toMatchObject({
        redirect: gatewayPaths.traffic, redirectQuery: { tab: 'analysis', view: 'records', scope },
      })
      expect(path(address)).not.toHaveProperty('component')
    }
    expect(path(gatewayPaths.traffic)?.meta).toMatchObject({ requiresAdmin: true, requiresAuth: true })
    expect(path('/usage')).toHaveProperty('component')
    expect(path('/usage')).not.toHaveProperty('redirect')
  })

  it('keeps recharge and platform settings on direct routes', () => {
    const path = (address: string) => routerHarness.routes.find(route => route.path === address)
    expect(path('/purchase')?.meta).toMatchObject({
      titleKey: 'nav.recharge', descriptionKey: 'purchase.rechargeDescription',
    })
    expect(path('/admin/settings')?.meta).toMatchObject({ requiresAdmin: true })
    expect(path('/admin/settings/platform')?.redirect).toBe('/admin/settings')
    for (const old of ['/admin/settings/features', '/admin/settings/features/available-channels']) {
      expect(path(old)?.redirect).toBe('/admin/settings')
      expect(path(old)).not.toHaveProperty('component')
    }
    expect(path('/admin/settings/features/payment')?.redirect).toBe('/admin/orders/settings')
    expect(path('/admin/settings/features/affiliate')?.redirect).toBe('/admin/affiliates/settings')
    for (const old of ['/admin/ops/settings', '/admin/settings/features/ops-monitoring']) {
      expect(path(old)).toMatchObject({ redirect: gatewayPaths.traffic, redirectQuery: { settings: '1' } })
      expect(path(old)?.omitQueryOnRedirect).toEqual(expect.arrayContaining(['open_error_details', 'alert_rule_id', 'fullscreen']))
    }
    for (const [alias, target] of gatewayAliases) expect(path(alias)?.redirect).toBe(target)
  })

  it.each(['/purchase', '/orders'])('opens %s for signed-in users independently of checkout', async path => {
    const meta = routerHarness.routes.find(route => route.path === path)?.meta
    expect(meta).toMatchObject({ requiresAuth: true, requiresAdmin: false })
    expect(meta).not.toHaveProperty('userFeature')
    expect(meta).not.toHaveProperty('requiresPayment')
    for (const admin of [false, true]) {
      authStore.isAdmin = admin
      for (const enabled of [undefined, false, true]) {
        appStore.publicSettingsLoaded = enabled !== undefined
        appStore.cachedPublicSettings = enabled === undefined ? null : { payment_enabled: enabled }
        const signedIn = runGuard(meta!, path)
        await signedIn.navigation
        expect(signedIn.next).toHaveBeenCalledWith()
      }
    }
    expect(appStore.fetchPublicSettings).not.toHaveBeenCalled()
    authStore.isAdmin = false
    authStore.isAuthenticated = false
    const visitor = runGuard(meta!, path)
    await visitor.navigation
    expect(visitor.next).toHaveBeenCalledWith({ path: '/login', query: { redirect: path } })
  })

  it.each([
    ['/payment/qrcode', 'payment', 'payment_enabled'],
    ['/affiliate', 'affiliate', 'affiliate_enabled'],
    ['/available-channels', 'available-channels', 'available_channels_enabled'],
  ] as const)('checks availability on protected feature routes at %s', async (path, feature, key) => {
    const meta = routerHarness.routes.find(route => route.path === path)?.meta
    expect(meta?.userFeature).toBe(feature)
    appStore.publicSettingsLoaded = true
    for (const admin of [false, true]) {
      authStore.isAdmin = admin
      appStore.cachedPublicSettings = { [key]: false }
      const hidden = runGuard(meta!, path)
      await hidden.navigation
      expect(hidden.next).toHaveBeenCalledWith({ path: '/feature-unavailable', query: { feature } })
      appStore.cachedPublicSettings = { [key]: true }
      const ready = runGuard(meta!, path)
      await ready.navigation
      expect(ready.next).toHaveBeenCalledWith()
    }
  })

  it('checks current group access before opening a configured channel catalog', async () => {
    appStore.publicSettingsLoaded = true
    appStore.cachedPublicSettings = { available_channels_enabled: true }
    const path = '/available-channels'
    const meta = routerHarness.routes.find(route => route.path === path)!.meta!
    for (const admin of [false, true]) {
      authStore.isAdmin = admin
      authStore.refreshUser.mockResolvedValueOnce({ has_available_channels: false })
      const hidden = runGuard(meta, path)
      await hidden.navigation
      expect(hidden.next).toHaveBeenCalledWith({ path: '/feature-unavailable', query: { feature: 'available-channels' } })
      const allowed = runGuard(meta, path)
      await allowed.navigation
      expect(allowed.next).toHaveBeenCalledWith()
    }
  })

  it('opens the old updates bookmark only for a standard administrator, without a standalone page', async () => {
    const path = '/admin/settings/updates'
    const route = routerHarness.routes.find(record => record.path === path)!
    expect(route).not.toHaveProperty('component')
    const visit = async () => {
      const { navigation, next } = runGuard(route.meta!, path)
      await navigation
      return next.mock.calls[0][0]
    }
    authStore.isAuthenticated = false
    expect(await visit()).toEqual({ path: '/login', query: { redirect: path } })
    authStore.isAuthenticated = true
    expect(await visit()).toBe('/dashboard')
    authStore.isAdmin = true
    expect(await visit()).toBe('/admin/dashboard#system-updates')
    authStore.isSimpleMode = true
    expect(await visit()).toBe('/admin/dashboard')
  })

  it.each(Object.values(gatewayPaths))('protects the actual gateway route %s', async path => {
    const matches = routerHarness.routes.filter(record => record.path === path)
    expect(matches).toHaveLength(1)
    const meta = matches[0].meta!
    expect(meta).toMatchObject({ requiresAdmin: true, requiresAuth: true })
    expect(meta.titleKey).toMatch(/^nav\.gateway/)
    const denied = runGuard(meta, path)
    await denied.navigation
    expect(denied.next).toHaveBeenCalledWith('/dashboard')
    authStore.isAdmin = true
    const allowed = runGuard(meta, path)
    await allowed.navigation
    expect(allowed.next).toHaveBeenCalledWith()
    authStore.isSimpleMode = true
    const simple = runGuard(meta, path)
    await simple.navigation
    if (path === gatewayPaths.models) expect(simple.next).toHaveBeenCalledWith('/admin/dashboard')
    else expect(simple.next).toHaveBeenCalledWith()
  })

  it('resolves the run mode before showing traffic, while retaining the simple overview', async () => {
    authStore.isAdmin = true
    const pending = createDeferred<boolean>()
    authStore.refreshUser.mockImplementationOnce(async () => {
      authStore.isSimpleMode = await pending.promise
    })
    const { navigation, next } = runGuard({ requiresAdmin: true }, gatewayPaths.traffic)
    await Promise.resolve()
    expect(next).not.toHaveBeenCalled()
    pending.resolve(true)
    await navigation
    expect(next).toHaveBeenCalledWith()
  })

  it.each([gatewayPaths.models, '/admin/groups'])('waits for run mode before rendering %s on reload', async (path) => {
    authStore.isAdmin = true
    const pending = createDeferred<boolean>()
    authStore.refreshUser.mockImplementationOnce(async () => {
      authStore.isSimpleMode = await pending.promise
    })
    const { navigation, next } = runGuard({ requiresAdmin: true }, path)
    await Promise.resolve()
    expect(next).not.toHaveBeenCalled()
    pending.resolve(true)
    await navigation
    expect(next).toHaveBeenCalledWith('/admin/dashboard')
  })

  it('keeps model settings closed when the run mode cannot be confirmed', async () => {
    authStore.isAdmin = true
    authStore.refreshUser.mockRejectedValueOnce(new Error('unavailable'))
    const { navigation, next } = runGuard({ requiresAdmin: true }, gatewayPaths.models)
    await navigation
    expect(next).toHaveBeenCalledWith('/admin/dashboard')
  })

  it('waits for the first public-settings request before deciding payment access', async () => {
    const deferred = createDeferred<{ payment_enabled: boolean }>()
    appStore.fetchPublicSettings.mockImplementation(async () => {
      const settings = await deferred.promise
      appStore.cachedPublicSettings = settings
      appStore.publicSettingsLoaded = true
      return settings
    })

    const { navigation, next } = runGuard({ requiresPayment: true }, '/payment/qrcode')

    await vi.waitFor(() => expect(appStore.fetchPublicSettings).toHaveBeenCalledTimes(1))
    expect(next).not.toHaveBeenCalled()

    deferred.resolve({ payment_enabled: true })
    await navigation
    expect(next).toHaveBeenCalledOnce()
    expect(next).toHaveBeenCalledWith()
  })

  it.each([
    ['payment', { requiresPayment: true }, '/payment/qrcode'],
  ])('does not treat a failed %s settings load as explicitly disabled', async (_name, meta, path) => {
    appStore.fetchPublicSettings.mockResolvedValue(null)

    const { navigation, next } = runGuard(meta, path)
    await navigation

    expect(appStore.publicSettingsLoaded).toBe(false)
    expect(next).toHaveBeenCalledOnce()
    expect(next).toHaveBeenCalledWith()
  })

  it.each([
    ['payment', { requiresPayment: true }, { payment_enabled: false }, { path: '/feature-unavailable', query: { feature: 'payment' } }],
  ])('redirects when loaded settings explicitly disable %s', async (_name, meta, settings, target) => {
    appStore.cachedPublicSettings = settings
    appStore.publicSettingsLoaded = true

    const { navigation, next } = runGuard(meta, '/feature')
    await navigation

    expect(appStore.fetchPublicSettings).not.toHaveBeenCalled()
    expect(next).toHaveBeenCalledOnce()
    expect(next).toHaveBeenCalledWith(target)
  })
})
