import { computed, onMounted } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { useOnboardingTour } from '@/composables/useOnboardingTour'
import { useOnboardingStore } from '@/stores/onboarding'
import AppSidebar from './AppSidebar'
import './AppLayout.css'

import * as ui from '@/ui/view'

export default ui.view('AppLayout', [], [], [], (ctx) => {
  const route = useRoute()
  const { t, te } = useI18n()
  const authStore = useAuthStore()
  const isAdmin = computed(() => authStore.user?.role === 'admin')

  const pageTitle = computed(() => {
    const key = typeof route.meta.titleKey === 'string' ? route.meta.titleKey : ''
    if (key && te(key)) return t(key)
    return typeof route.meta.title === 'string' ? route.meta.title : ''
  })

  const { replayTour } = useOnboardingTour({
    storageKey: isAdmin.value ? 'admin_guide' : 'user_guide',
    autoStart: true,
  })

  const onboardingStore = useOnboardingStore()

  onMounted(() => {
    onboardingStore.setReplayCallback(replayTour)
  })

  const exposedHandle = ctx.expose({ replayTour })

  const $ = ui.bindings({ pageTitle })
  return Object.assign(
    () => (
      <div className="app-layout">
        <a href="#page-main" className="app-layout__skip">{t('nav.skipContent')}</a>
        <AppSidebar pageTitle={$.pageTitle} />
        <main id="page-main" className="app-layout__page" tabIndex={-1} aria-label={$.pageTitle || undefined}>
          <div className="page-shell">
            <div className={route.meta.requiresAdmin ? 'page-shell__content admin-page' : 'page-shell__content'}>
              {ctx.slot('default', {})}
            </div>
          </div>
        </main>
      </div>
    ),
    { handle: exposedHandle },
  )
})
