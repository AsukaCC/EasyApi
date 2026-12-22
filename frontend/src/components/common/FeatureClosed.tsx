import { buttonVariants } from '@asukacc/liquid-sc/button'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { RouterLink } from '@/router/navigation'
import { useAuthStore } from '@/stores/auth'

export default observer(function FeatureClosed() {
  const { t } = useI18n()
  const authStore = useAuthStore()
  return (
    <section className="card card-body mx-auto flex w-full max-w-xl flex-col items-center gap-4 text-center">
      <p>{t('featureUnavailable.description')}</p>
      {authStore.isAdmin && (
        <RouterLink to="/admin/settings/features" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
          {t('nav.settingsFeatures')}
        </RouterLink>
      )}
    </section>
  )
})
