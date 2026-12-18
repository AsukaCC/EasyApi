import { RouterView, useRouter, useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { LiquidProviders } from '@/components/liquid'
import { lazy, Suspense, useEffect } from 'react'
import { observer } from 'mobx-react-lite'
import { reaction } from 'mobx'
import Toast from '@/components/common/Toast'
import NavigationProgress from '@/components/common/NavigationProgress'
import { resolveRouteDocumentTitle } from '@/router/title'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { useSubscriptionStore } from '@/stores/subscriptions'
import { useAdminComplianceStore } from '@/stores/adminCompliance'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import { getSetupStatus } from '@/api/setup'
import { updateFavicon } from '@/utils/branding'
import { FeatureFlags, isFeatureFlagEnabled } from '@/utils/featureFlags'
import { resolveSiteBillingMode } from '@/utils/siteBillingMode'
import { ensureRouteMessages } from '@/i18n'
import { scheduleIdle } from '@/utils/scheduleIdle'

const AdminComplianceDialog = lazy(() => import('@/components/admin/AdminComplianceDialog'))

export default observer(function App() {
  const router = useRouter()
  const { locale } = useI18n()
  const route = useRoute()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const subscriptionStore = useSubscriptionStore()
  const adminComplianceStore = useAdminComplianceStore()
  const adminSettingsStore = useAdminSettingsStore()

  useEffect(() => {
    function updateDocumentTitle() {
      const customMenuItems = [
        ...(appStore.cachedPublicSettings?.custom_menu_items ?? []),
        ...(authStore.isAdmin ? adminSettingsStore.customMenuItems : []),
      ]
      document.title = resolveRouteDocumentTitle(route, appStore.siteName, customMenuItems, {
        billingMode: resolveSiteBillingMode(appStore.cachedPublicSettings),
      })
    }

    // Watch for site settings changes and update favicon/title
    const stopLogo = reaction(
      () => appStore.siteLogo,
      (newLogo) => {
        if (newLogo) {
          updateFavicon(newLogo)
        }
      },
      { fireImmediately: true },
    )

    const stopTitle = reaction(
      () => [
        route.fullPath,
        route.meta.title,
        route.meta.titleKey,
        appStore.siteName,
        appStore.cachedPublicSettings?.custom_menu_items,
        appStore.cachedPublicSettings?.subscription_enabled,
        appStore.cachedPublicSettings?.payment_balance_disabled,
        authStore.isAdmin,
        adminSettingsStore.customMenuItems,
      ],
      updateDocumentTitle,
      { fireImmediately: true },
    )

    function onAdminComplianceRequired(event: Event) {
      const detail = (event as CustomEvent<Record<string, string>>).detail || {}
      adminComplianceStore.requireAcknowledgement(detail)
    }

    // 订阅功能开关（opt-out）。关闭后不再预加载/轮询订阅接口；开关在登录后才到达时补启动，反向则清空。
    const subscriptionFeatureEnabled = () => isFeatureFlagEnabled(FeatureFlags.subscription)

    function startSubscriptionSync() {
      scheduleIdle(() => {
        if (!authStore.isAuthenticated || !subscriptionFeatureEnabled()) return
        subscriptionStore.fetchActiveSubscriptions().catch((error) => {
          console.error('Failed to preload subscriptions:', error)
        })
        subscriptionStore.startPolling()
      })
    }

    const stopSubscription = reaction(subscriptionFeatureEnabled, (enabled) => {
      if (!authStore.isAuthenticated) return
      if (enabled) {
        startSubscriptionSync()
      } else {
        subscriptionStore.clear()
      }
    })

    const stopAuth = reaction(
      () => authStore.isAuthenticated,
      (isAuthenticated) => {
        if (isAuthenticated) {
          if (authStore.isAdmin && !adminComplianceStore.initialized) {
            adminComplianceStore.fetchStatus().catch((error) => {
              console.error('Failed to fetch admin compliance status:', error)
            })
          }

          // User logged in: preload subscriptions and start polling (skipped when the
          // subscription feature is switched off; see the flag watcher below)
          if (subscriptionFeatureEnabled()) {
            startSubscriptionSync()
          }
          void ensureRouteMessages(authStore.isAdmin ? '/admin/dashboard' : '/dashboard')
        } else {
          // User logged out: clear data and stop polling
          subscriptionStore.clear()
          adminComplianceStore.reset()
        }
      },
      { fireImmediately: true },
    )

    let active = true
    window.addEventListener('admin-compliance-required', onAdminComplianceRequired)
    void Promise.allSettled([getSetupStatus(), appStore.fetchPublicSettings()]).then(([result]) => {
      if (!active) return
      if (result.status === 'fulfilled' && result.value.needs_setup && route.path !== '/setup') {
        void router.replace('/setup')
        return
      }
      updateDocumentTitle()
    })
    return () => {
      active = false
      stopAuth()
      stopSubscription()
      stopTitle()
      stopLogo()
      window.removeEventListener('admin-compliance-required', onAdminComplianceRequired)
    }
  }, [appStore, authStore, router, route, subscriptionStore, adminSettingsStore, adminComplianceStore])
  return (
    <LiquidProviders locale={locale.value}>
      <NavigationProgress />
      <Suspense fallback={<progress />}>
        <RouterView />
      </Suspense>
      <Toast />
      {authStore.isAdmin && (
        <Suspense fallback={null}>
          <AdminComplianceDialog />
        </Suspense>
      )}
    </LiquidProviders>
  )
})
