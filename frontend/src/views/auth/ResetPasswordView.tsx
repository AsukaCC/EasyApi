import PasswordStrength from '@/components/auth/PasswordStrength'
import { passwordIssue } from '@/utils/passwordPolicy'
import { buttonVariants } from '@/components/liquid'
import { AuthField, AuthSubmit } from '@/components/auth/AuthForm'
import { ref, reactive, computed, onMounted, watch } from '@/ui/state'
import { RouterLink, useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores'
import { resetPassword } from '@/api/auth'

import * as ui from '@/ui/view'

export default ui.view('ResetPasswordView', [], [], [], (_ctx) => {
  const { t } = useI18n()

  // ==================== Router & Stores ====================

  const route = useRoute()
  const appStore = useAppStore()

  // ==================== State ====================

  const isLoading = ref<boolean>(false)
  const isSuccess = ref<boolean>(false)
  const errorMessage = ref<string>('')

  // URL parameters
  const email = ref<string>('')
  const token = ref<string>('')

  const formData = reactive({
    password: '',
    confirmPassword: '',
  })

  const errors = reactive({
    password: '',
    confirmPassword: '',
  })

  const validationToastMessage = computed(() => errors.password || errors.confirmPassword || '')

  watch(validationToastMessage, (value, previousValue) => {
    if (value && value !== previousValue) {
      appStore.showError(value)
    }
  })

  // Check if the reset link is valid (has email and token)
  const isInvalidLink = computed(() => !email.value || !token.value)

  // ==================== Lifecycle ====================

  onMounted(() => {
    // Get email and token from URL query parameters
    email.value = (route.query.email as string) || ''
    token.value = (route.query.token as string) || ''

    if (!email.value || !token.value) {
      appStore.showError(t('auth.invalidResetLink'))
    }
  })

  // ==================== Validation ====================

  function validateForm(): boolean {
    errors.password = ''
    errors.confirmPassword = ''

    let isValid = true

    // Password validation
    const issue = formData.password ? passwordIssue(formData.password) : 'auth.passwordRequired'
    if (issue) {
      errors.password = t(issue)
      isValid = false
    }

    // Confirm password validation
    if (!formData.confirmPassword) {
      errors.confirmPassword = t('auth.confirmPasswordRequired')
      isValid = false
    } else if (formData.password !== formData.confirmPassword) {
      errors.confirmPassword = t('auth.passwordsDoNotMatch')
      isValid = false
    }

    return isValid
  }

  // ==================== Form Handlers ====================

  async function handleSubmit(): Promise<void> {
    errorMessage.value = ''

    if (!validateForm()) {
      return
    }

    isLoading.value = true

    try {
      await resetPassword({
        email: email.value,
        token: token.value,
        new_password: formData.password,
      })

      isSuccess.value = true
      appStore.showSuccess(t('auth.passwordResetSuccess'))
    } catch (error: unknown) {
      const err = error as { message?: string; response?: { data?: { detail?: string; code?: string } } }

      // Check for invalid/expired token error
      if (err.response?.data?.code === 'INVALID_RESET_TOKEN') {
        errorMessage.value = t('auth.invalidOrExpiredToken')
      } else if (err.response?.data?.detail) {
        errorMessage.value = err.response.data.detail
      } else if (err.message) {
        errorMessage.value = err.message
      } else {
        errorMessage.value = t('auth.resetPasswordFailed')
      }

      appStore.showError(errorMessage.value)
    } finally {
      isLoading.value = false
    }
  }

  const $ = ui.bindings({
    t,
    isInvalidLink,
    isSuccess,
    handleSubmit,
    email,
    isLoading,
    errors,
    formData,
  })

  return () => (
    <AuthLayout
      slots={{
        footer: $.isSuccess ? undefined : () => (
          <p>
            {$.t('auth.rememberedPassword')}{' '}
            <RouterLink className="auth-link" to="/login">{$.t('auth.signIn')}</RouterLink>
          </p>
        ),
      }}
    >
      <div className="grid gap-2 text-center">
        <h2 className="text-xl font-semibold text-foreground">{$.t('auth.resetPasswordTitle')}</h2>
        {!$.isInvalidLink && !$.isSuccess && (
          <p className="text-sm leading-relaxed text-muted-foreground">{$.t('auth.resetPasswordHint')}</p>
        )}
      </div>

      {$.isInvalidLink ? (
        <div role="alert" className="grid justify-items-center gap-3 text-center">
          <Icon name="exclamationCircle" size="lg" className="text-destructive" />
          <h3 className="font-semibold">{$.t('auth.invalidResetLink')}</h3>
          <p className="text-sm text-muted-foreground">{$.t('auth.invalidResetLinkHint')}</p>
          <RouterLink className="auth-link" to="/forgot-password">
            {$.t('auth.requestNewResetLink')}
          </RouterLink>
        </div>
      ) : $.isSuccess ? (
        <div role="status" className="grid justify-items-center gap-3 text-center">
          <Icon name="checkCircle" size="lg" className="text-success" />
          <h3 className="font-semibold">{$.t('auth.passwordResetSuccess')}</h3>
          <p className="text-sm text-muted-foreground">{$.t('auth.passwordResetSuccessHint')}</p>
          <RouterLink className={buttonVariants({ className: 'h-11 w-full rounded-xl' })} to="/login">
            <Icon name="login" size="sm" />
            {$.t('auth.signIn')}
          </RouterLink>
        </div>
      ) : (
        <form className="auth-form" onSubmit={ui.event(['prevent'], $.handleSubmit)}>
          <AuthField
            id="email"
            icon="mail"
            label={$.t('auth.emailLabel')}
            type="email"
            autoComplete="email"
            value={$.email}
            readOnly
            disabled
          />
          <div className="grid gap-1.5">
            <AuthField
              id="password"
              icon="lock"
              label={$.t('auth.newPassword')}
              type="password"
              autoComplete="new-password"
              aria-describedby="password-hint"
              required
              disabled={$.isLoading}
              aria-invalid={Boolean($.formData.password && passwordIssue($.formData.password))}
              placeholder={$.t('auth.newPasswordPlaceholder')}
              value={$.formData.password}
              onChange={(event) => { $.formData.password = event.currentTarget.value }}
            />
            <PasswordStrength id="password-hint" value={$.formData.password} />
          </div>
          <AuthField
            id="confirmPassword"
            icon="lock"
            label={$.t('auth.confirmPassword')}
            type="password"
            autoComplete="new-password"
            required
            disabled={$.isLoading}
            aria-invalid={Boolean($.errors.confirmPassword)}
            placeholder={$.t('auth.confirmPasswordPlaceholder')}
            value={$.formData.confirmPassword}
            onChange={(event) => { $.formData.confirmPassword = event.currentTarget.value }}
          />
          <AuthSubmit
            icon="checkCircle"
            loading={$.isLoading}
            loadingText={$.t('auth.resettingPassword')}
            disabled={$.isLoading || Boolean(passwordIssue($.formData.password))}
          >
            {$.t('auth.resetPassword')}
          </AuthSubmit>
        </form>
      )}
    </AuthLayout>
  )
})
