import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { userAPI } from '@/api'
import { extractApiErrorMessage } from '@/utils/apiError'

import * as ui from '@/ui/view'

export default ui.view('ProfileEditForm', ['initialUsername'], [], [], (ctx) => {
  const props = ctx.defaults<{ initialUsername: string }>({ initialUsername: '' })
  const { t } = useI18n()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  const username = ref(props.initialUsername)
  let savedUsername = props.initialUsername
  const loading = ref(false)

  watch(
    () => props.initialUsername,
    (val) => {
      if (username.value === savedUsername) username.value = val
      savedUsername = val
    },
  )

  const handleUpdateProfile = async () => {
    if (!username.value.trim()) {
      appStore.showError(t('profile.usernameRequired'))
      return
    }

    loading.value = true
    const submittedUsername = username.value.trim()
    try {
      const updatedUser = await userAPI.updateProfile({
        username: submittedUsername,
      })
      if (username.value.trim() === submittedUsername) username.value = updatedUser.username
      savedUsername = updatedUser.username
      authStore.user = updatedUser
      appStore.showSuccess(t('profile.updateSuccess'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('profile.updateFailed')))
    } finally {
      loading.value = false
    }
  }

  return () => (
    <form className="flex min-w-0 items-end gap-3 border-t pt-4" onSubmit={event => { event.preventDefault(); void handleUpdateProfile() }}>
      <div className="min-w-0 flex-1 space-y-1.5">
        <LiquidLabel htmlFor="profile-username">{t('profile.username')}</LiquidLabel>
        <LiquidInput id="profile-username" value={username.value} autoComplete="username"
          placeholder={t('profile.enterUsername')} disabled={loading.value} required
          onChange={event => { username.value = event.currentTarget.value }} />
      </div>
      <LiquidButton type="submit" loading={loading.value}
        disabled={loading.value || !username.value.trim() || username.value.trim() === props.initialUsername}>
        {t('profile.updateProfile')}
      </LiquidButton>
    </form>
  )
})
