import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { LiquidCard } from '@/components/liquid'
import AppLayout from '@/components/layout/AppLayout'
import ProfileBalanceNotifyCard from '@/components/user/profile/ProfileBalanceNotifyCard'
import ProfileInfoCard from '@/components/user/profile/ProfileInfoCard'
import ProfilePasswordForm from '@/components/user/profile/ProfilePasswordForm'
import ProfileTotpCard from '@/components/user/profile/ProfileTotpCard'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { view } from '@/ui/view'

export default view('ProfileView', [], [], [], () => {
  const { t } = useI18n()
  const app = useAppStore()
  const auth = useAuthStore()
  const user = computed(() => auth.user)
  const contact = ref('')
  const notify = ref(false)
  const threshold = ref(0)

  onMounted(async () => {
    const result = new URLSearchParams(window.location.hash.slice(1)).get('google_link')
    if (result) window.history.replaceState(window.history.state, '', window.location.pathname + window.location.search)
    const [refresh, settings] = await Promise.allSettled([auth.refreshUser(), app.fetchPublicSettings()])
    if (settings.status === 'fulfilled' && settings.value) {
      contact.value = settings.value.contact_info || ''
      notify.value = settings.value.balance_low_notify_enabled ?? false
      threshold.value = settings.value.balance_low_notify_threshold ?? 0
    }
    if (refresh.status === 'rejected') {
      app.showError(t('profile.loadFailed'))
    } else if (result === 'linked' && user.value?.google_bound) {
      app.showSuccess(t('profile.authBindings.bindSuccess'))
    } else if (result) {
      const errors: Record<string, string> = {
        conflict: 'profile.authBindings.conflict',
        expired: 'profile.authBindings.expired',
        cancelled: 'profile.authBindings.cancelled',
      }
      app.showError(t(Object.prototype.hasOwnProperty.call(errors, result) ? errors[result] : 'profile.authBindings.failed'))
    }
  })

  return () => (
    <AppLayout>
      <div data-testid="profile-shell" className="page-stack page-stack--medium">
        {user.value && <ProfileInfoCard user={user.value} />}
        <ProfileTotpCard />
        <ProfilePasswordForm />
        {user.value && notify.value && (
          <ProfileBalanceNotifyCard
            enabled={user.value.balance_notify_enabled ?? true}
            threshold={user.value.balance_notify_threshold}
            extraEmails={user.value.balance_notify_extra_emails ?? []}
            systemDefaultThreshold={threshold.value}
            userEmail={user.value.email}
          />
        )}
        {contact.value && (
          <LiquidCard glass={false} className="gap-2 p-5">
            <h2 className="text-base font-semibold">{t('common.contactSupport')}</h2>
            <p className="break-words text-sm text-muted-foreground">{contact.value}</p>
          </LiquidCard>
        )}
      </div>
    </AppLayout>
  )
})
