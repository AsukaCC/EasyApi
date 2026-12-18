import { computed, onMounted } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { useOnboardingTour } from '@/composables/useOnboardingTour'
import { useOnboardingStore } from '@/stores/onboarding'
import { resolveSiteBillingMode } from '@/utils/siteBillingMode'
import AppTopNav from './AppTopNav'
import AppSidebar from './AppSidebar'
import './AppLayout.css'

import * as ui from '@/ui/view'

export default ui.view('AppLayout', ['hideHeader'], [], [], (ctx) => {
  const props = ctx.defaults<{
    hideHeader?: boolean
  }>({
    hideHeader: false,
  })

  const SELF_HEADER_ROUTES = new Set([
    'SupportTickets',
    'AdminSupportTickets',
    'UsageGuide',
    'ModelPlaza',
    'ImageWorkbench',
    'FeatureUnavailable',
    'CustomPage',
    'PaymentQRCode',
    'AirwallexPayment',
    'AdminOps',
  ])

  const route = useRoute()
  const { t, te } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const isAdmin = computed(() => authStore.user?.role === 'admin')

  const hasSelfHeader = computed(() => {
    if (props.hideHeader) return true
    if (route.meta.settingsSection) return true
    const name = typeof route.name === 'string' ? route.name : ''
    return SELF_HEADER_ROUTES.has(name)
  })

  const pageTitle = computed(() => {
    if (route.path === '/purchase') {
      const mode = resolveSiteBillingMode(appStore.cachedPublicSettings)
      if (mode === 'recharge_only' && te('nav.recharge')) return t('nav.recharge')
      if (mode === 'subscription_only' && te('nav.subscribe')) return t('nav.subscribe')
    }
    const key = typeof route.meta.titleKey === 'string' ? route.meta.titleKey : ''
    if (key && te(key)) return t(key)
    return typeof route.meta.title === 'string' ? route.meta.title : ''
  })

  const pageDescription = computed(() => {
    const key = typeof route.meta.descriptionKey === 'string' ? route.meta.descriptionKey : ''
    if (key && te(key)) return t(key)
    return ''
  })

  const showPageHeader = computed(() => !hasSelfHeader.value && Boolean(pageTitle.value))

  const { replayTour } = useOnboardingTour({
    storageKey: isAdmin.value ? 'admin_guide' : 'user_guide',
    autoStart: true,
  })

  const onboardingStore = useOnboardingStore()

  onMounted(() => {
    onboardingStore.setReplayCallback(replayTour)
  })

  const exposedHandle = ctx.expose({ replayTour })

  const $ = ui.bindings({ isAdmin, pageTitle, pageDescription, showPageHeader })
  return Object.assign(
    () => (
      <div data-s-48c563978="" className="app-layout">
        {
          <div data-s-48c563978="" className="app-layout__content">
            {<AppTopNav {...ui.props({ 'data-s-48c563978': '' })} />}
            {
              <main data-s-48c563978="" className="app-layout__main">
                {$.isAdmin ? (
                  <AppSidebar {...ui.props({ 'data-s-48c563978': '', adminMenuOnly: true })} />
                ) : null}
                {
                  <div data-s-48c563978="" className="app-layout__page">
                    {
                      <div data-s-48c563978="" className="page-shell">
                        {
                          <div data-s-48c563978="" className="page-shell__content">
                            {$.showPageHeader ? (
                              <header data-s-48c563978="" className="page-head">
                                {
                                  <div data-s-48c563978="" className="page-head__body">
                                    {
                                      <h1 data-s-48c563978="" className="page-head__title">
                                        {ui.text($.pageTitle)}
                                      </h1>
                                    }
                                    {$.pageDescription ? (
                                      <p data-s-48c563978="" className="page-head__desc">
                                        {ui.text($.pageDescription)}
                                      </p>
                                    ) : null}
                                  </div>
                                }
                                {ctx.slots['header-actions'] ? (
                                  <div data-s-48c563978="" className="page-head__actions">
                                    {ctx.slot('header-actions', { 'data-s-48c563978': '' })}
                                  </div>
                                ) : null}
                              </header>
                            ) : null}
                            {ctx.slot('default', { 'data-s-48c563978': '' })}
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
              </main>
            }
          </div>
        }
      </div>
    ),
    { handle: exposedHandle },
  )
})
