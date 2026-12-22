import { RouterView, useRouter, useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { LiquidProviders } from '@/components/liquid'
import { Suspense, useEffect } from 'react'
import { observer } from 'mobx-react-lite'
import { reaction } from 'mobx'
import Toast from '@/components/common/Toast'
import NavigationProgress from '@/components/common/NavigationProgress'
import { resolveRouteDocumentTitle } from '@/router/title'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import { getSetupStatus } from '@/api/setup'
import { updateFavicon } from '@/utils/branding'
import { ensureRouteMessages } from '@/i18n'

export default observer(function App() {
  const router = useRouter()
  const { locale } = useI18n()
  const route = useRoute()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const adminSettingsStore = useAdminSettingsStore()

  useEffect(() => {
    function updateDocumentTitle() {
      const customMenuItems = [
        ...(appStore.cachedPublicSettings?.custom_menu_items ?? []),
        ...(authStore.isAdmin ? adminSettingsStore.customMenuItems : []),
      ]
      document.title = resolveRouteDocumentTitle(route, appStore.siteName, customMenuItems)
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
        authStore.isAdmin,
        adminSettingsStore.customMenuItems,
      ],
      updateDocumentTitle,
      { fireImmediately: true },
    )

    const stopAuth = reaction(
      () => authStore.isAuthenticated,
      (isAuthenticated) => {
        if (isAuthenticated) {
          void ensureRouteMessages(authStore.isAdmin ? '/admin/dashboard' : '/dashboard')
        }
      },
      { fireImmediately: true },
    )

    let active = true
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
      stopTitle()
      stopLogo()
    }
  }, [appStore, authStore, router, route, adminSettingsStore])
  return (
    <LiquidProviders locale={locale.value}>
      <NavigationProgress />
      <Suspense fallback={<progress />}>
        <RouterView />
      </Suspense>
      <Toast />
    </LiquidProviders>
  )
})
