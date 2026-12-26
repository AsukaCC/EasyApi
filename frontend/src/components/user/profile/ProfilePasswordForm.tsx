import PasswordStrength from '@/components/auth/PasswordStrength'
import { passwordIssue } from '@/utils/passwordPolicy'
import { LiquidButton, LiquidCard, LiquidInput, LiquidLabel } from '@/components/liquid'
import { ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { userAPI } from '@/api'
import { extractApiErrorMessage } from '@/utils/apiError'

import { useProfileSignIn } from './useProfileSignIn'
import * as ui from '@/ui/view'

export default ui.view('ProfilePasswordForm', [], [], [], () => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const signInAgain = useProfileSignIn()
  const loading = ref(false)
  const form = ref({
    old_password: '',
    new_password: '',
    confirm_password: '',
  })

  const handleChangePassword = async () => {
    if (form.value.new_password !== form.value.confirm_password) {
      appStore.showError(t('profile.passwordsNotMatch'))
      return
    }

    const issue = passwordIssue(form.value.new_password)
    if (issue) {
      appStore.showError(t(issue))
      return
    }

    loading.value = true
    try {
      await userAPI.changePassword(form.value.old_password, form.value.new_password)
      form.value = { old_password: '', new_password: '', confirm_password: '' }
      appStore.showSuccess(t('profile.signInAgain'))
      await signInAgain()
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('profile.passwordChangeFailed')))
    } finally {
      loading.value = false
    }
  }

  return () => (
    <LiquidCard glass={false} className="gap-4 p-5">
      <h2 className="text-base font-semibold">{t('profile.changePassword')}</h2>
      <form className="grid min-w-0 gap-4 lg:grid-cols-3"
        onSubmit={event => { event.preventDefault(); void handleChangePassword() }}>
        <div className="min-w-0 space-y-1.5">
          <LiquidLabel htmlFor="profile-current">{t('profile.currentPassword')}</LiquidLabel>
          <LiquidInput id="profile-current" type="password" autoComplete="current-password" required
            value={form.value.old_password} disabled={loading.value}
            onChange={event => { form.value.old_password = event.currentTarget.value }} />
        </div>
        <div className="min-w-0 space-y-1.5">
          <LiquidLabel htmlFor="profile-new">{t('profile.newPassword')}</LiquidLabel>
          <LiquidInput id="profile-new" type="password" autoComplete="new-password" required
            aria-invalid={Boolean(form.value.new_password && passwordIssue(form.value.new_password))}
            value={form.value.new_password} disabled={loading.value} aria-describedby="profile-password-hint"
            onChange={event => { form.value.new_password = event.currentTarget.value }} />
          <PasswordStrength id="profile-password-hint" value={form.value.new_password} />
        </div>
        <div className="min-w-0 space-y-1.5">
          <LiquidLabel htmlFor="profile-confirm">{t('profile.confirmNewPassword')}</LiquidLabel>
          <LiquidInput id="profile-confirm" type="password" autoComplete="new-password" required
            value={form.value.confirm_password} disabled={loading.value}
            onChange={event => { form.value.confirm_password = event.currentTarget.value }} />
        </div>
        <div className="flex justify-end lg:col-span-3">
          <LiquidButton type="submit" loading={loading.value}
            disabled={loading.value || !form.value.old_password || Boolean(passwordIssue(form.value.new_password)) || !form.value.confirm_password}>
            {t('profile.changePasswordButton')}
          </LiquidButton>
        </div>
      </form>
    </LiquidCard>
  )
})
