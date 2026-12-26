import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import { useAuthStore } from '@/stores'
import { RouterLink } from '@/router/navigation'
import { LiquidCard, buttonVariants } from '@/components/liquid'

import * as ui from '@/ui/view'

export default ui.view('FeatureUnavailableView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const authStore = useAuthStore()
  const homePath = computed(() =>
    authStore.isAuthenticated ? (authStore.isAdmin ? '/admin/dashboard' : '/dashboard') : '/home',
  )

  return () => (
    <AppLayout>
      <LiquidCard glass={false} className="page-panel page-shell--wide flex-1 items-center justify-center gap-4 px-5 py-10 text-center">
        <span className="flex size-12 items-center justify-center rounded-2xl bg-primary/10 text-primary">
          <Icon name="lock" size="lg" />
        </span>
        <div className="max-w-lg space-y-1.5">
          <h1 className="text-base font-semibold">{t('featureUnavailable.title')}</h1>
          <p className="text-sm text-muted-foreground">{t('featureUnavailable.description')}</p>
        </div>
        <RouterLink className={buttonVariants({ variant: 'default' })} to={homePath.value}>
          <Icon name="home" size="sm" />{t('featureUnavailable.back')}
        </RouterLink>
      </LiquidCard>
    </AppLayout>
  )
})
