import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import { useAuthStore } from '@/stores'
import { RouterLink } from '@/router/navigation'
import { buttonVariants } from '@/components/liquid'
import './FeatureUnavailableView.css'

import * as ui from '@/ui/view'

export default ui.view('FeatureUnavailableView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const authStore = useAuthStore()
  const homePath = computed(() =>
    authStore.isAuthenticated ? (authStore.isAdmin ? '/admin/dashboard' : '/dashboard') : '/home',
  )

  const $ = ui.bindings({ t, homePath })
  return () => (
    <AppLayout {...ui.props({ 'data-s-1f79267bc': '' })}>
      {
        <main data-s-1f79267bc="" className="feature-unavailable">
          {
            <div data-s-1f79267bc="" className="feature-unavailable__icon">
              {<Icon {...ui.props({ 'data-s-1f79267bc': '', name: 'lock', size: 'lg' })} />}
            </div>
          }
          {<h1 data-s-1f79267bc="">{ui.text($.t('featureUnavailable.title'))}</h1>}
          {<p data-s-1f79267bc="">{ui.text($.t('featureUnavailable.description'))}</p>}
          {
            <RouterLink
              {...ui.props({ 'data-s-1f79267bc': '', className: buttonVariants({ variant: 'default' }), to: $.homePath })}
            >
              {<Icon {...ui.props({ 'data-s-1f79267bc': '', name: 'home', size: 'sm' })} />}{' '}
              {ui.text($.t('featureUnavailable.back'))}
            </RouterLink>
          }
        </main>
      }
    </AppLayout>
  )
})
