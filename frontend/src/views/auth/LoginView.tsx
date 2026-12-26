import { shallowRef as handleRef } from '@/ui/state'
import { AuthDivider, AuthField, AuthSubmit } from '@/components/auth/AuthForm'
import { computed, ref, reactive, onMounted, watch } from '@/ui/state'
import { RouterLink, useRouter } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import EmailOAuthButtons from '@/components/auth/EmailOAuthButtons'
import TotpLoginModal from '@/components/auth/TotpLoginModal'
import TurnstileWidget from '@/components/CaptchaChallenge'
import { useAuthStore, useAppStore } from '@/stores'
import {
  buildOAuthLoginStartURL,
  isTotp2FARequired,
  startOAuthLogin,
  type OAuthLoginStart,
} from '@/api/auth'
import type { TotpLoginResponse } from '@/types'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { clearAllAffiliateReferralCodes } from '@/utils/oauthAffiliate'

import * as ui from '@/ui/view'

export default ui.view('LoginView', [], [], [], (ctx) => {
  const { t } = useI18n()

  // ==================== Router & Stores ====================

  const router = useRouter()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  // ==================== State ====================

  const isLoading = ref<boolean>(false)
  const errorMessage = ref<string>('')
  const publicSettingsLoaded = ref<boolean>(false)

  // Public settings
  const registrationEnabled = ref<boolean>(false)
  const turnstileEnabled = ref<boolean>(false)
  const turnstileSiteKey = ref<string>('')
  const tencentCaptchaEnabled = ref<boolean>(false)
  const tencentCaptchaAppId = ref<string>('')
  const tencentCaptchaRegion = ref<string>('cn')
  const aliyunCaptchaEnabled = ref<boolean>(false)
  const aliyunCaptchaSceneId = ref<string>('')
  const aliyunCaptchaPrefix = ref<string>('')
  const aliyunCaptchaRegion = ref<string>('cn')
  const backendModeEnabled = ref<boolean>(false)
  const githubOAuthEnabled = ref<boolean>(false)
  const googleOAuthEnabled = ref<boolean>(false)
  const passwordResetEnabled = ref<boolean>(false)

  // Turnstile
  const turnstileRef = handleRef<React.ComponentRef<typeof TurnstileWidget> | null>(null)
  const turnstileToken = ref<string>('')
  const tencentCaptchaRandstr = ref<string>('')
  const aliyunCaptchaReady = computed(
    () =>
      aliyunCaptchaEnabled.value && Boolean(aliyunCaptchaSceneId.value) && Boolean(aliyunCaptchaPrefix.value),
  )
  // 动作触发式验证码（腾讯/阿里云）：提交、OAuth 启动 时弹窗验证
  const actionCaptchaEnabled = computed(
    () => (tencentCaptchaEnabled.value && Boolean(tencentCaptchaAppId.value)) || aliyunCaptchaReady.value,
  )
  const captchaEnabled = computed(
    () => (turnstileEnabled.value && Boolean(turnstileSiteKey.value)) || actionCaptchaEnabled.value,
  )

  // 2FA state
  const show2FAModal = ref<boolean>(false)
  const totpTempToken = ref<string>('')
  const totpUserEmailMasked = ref<string>('')
  const totpModalRef = handleRef<React.ComponentRef<typeof TotpLoginModal> | null>(null)

  const formData = reactive({
    email: '',
    password: '',
  })

  const errors = reactive({
    email: '',
    password: '',
    turnstile: '',
  })

  const validationToastMessage = computed(() => errors.email || errors.password || errors.turnstile || '')

  const authActionDisabled = computed(
    () => isLoading.value || !publicSettingsLoaded.value,
  )

  const showOAuthLogin = computed(
    () =>
      !backendModeEnabled.value &&
      (githubOAuthEnabled.value ||
        googleOAuthEnabled.value),
  )

  watch(validationToastMessage, (value, previousValue) => {
    if (value && value !== previousValue) {
      appStore.showError(value)
    }
  })

  // ==================== Lifecycle ====================

  onMounted(async () => {
    const expiredFlag = sessionStorage.getItem('auth_expired')
    if (expiredFlag) {
      sessionStorage.removeItem('auth_expired')
      const message = t('auth.reloginRequired')
      errorMessage.value = message
      appStore.showWarning(message)
    }

    try {
      const settings = await appStore.fetchPublicSettings()
      if (!settings) {
        throw new Error('Failed to load public settings')
      }
      registrationEnabled.value = settings.registration_enabled === true
      turnstileEnabled.value = settings.turnstile_enabled
      turnstileSiteKey.value = settings.turnstile_site_key || ''
      tencentCaptchaEnabled.value = settings.tencent_captcha_enabled === true
      tencentCaptchaAppId.value = settings.tencent_captcha_app_id || ''
      tencentCaptchaRegion.value = settings.tencent_captcha_region || 'cn'
      aliyunCaptchaEnabled.value = settings.aliyun_captcha_enabled === true
      aliyunCaptchaSceneId.value = settings.aliyun_captcha_scene_id || ''
      aliyunCaptchaPrefix.value = settings.aliyun_captcha_prefix || ''
      aliyunCaptchaRegion.value = settings.aliyun_captcha_region || 'cn'
      backendModeEnabled.value = settings.backend_mode_enabled
      githubOAuthEnabled.value = settings.github_oauth_enabled
      googleOAuthEnabled.value = settings.google_oauth_enabled
      passwordResetEnabled.value = settings.password_reset_enabled
    } catch (error) {
      console.error('Failed to load public settings:', error)
    } finally {
      publicSettingsLoaded.value = true
    }
  })

  // ==================== Turnstile Handlers ====================

  function onTurnstileVerify(token: string, randstr = ''): void {
    turnstileToken.value = token
    tencentCaptchaRandstr.value = randstr
    errors.turnstile = ''
  }

  function onTurnstileExpire(): void {
    turnstileToken.value = ''
    tencentCaptchaRandstr.value = ''
    errors.turnstile = t('auth.turnstileExpired')
  }

  function onTurnstileError(): void {
    turnstileToken.value = ''
    tencentCaptchaRandstr.value = ''
    errors.turnstile = t('auth.turnstileFailed')
  }

  function resetCaptchaProof(): void {
    turnstileRef.value?.reset()
    turnstileToken.value = ''
    tencentCaptchaRandstr.value = ''
    errors.turnstile = ''
  }

  async function acquireActionProof(): Promise<boolean> {
    if (!actionCaptchaEnabled.value) return true

    const proof = await turnstileRef.value?.verifyAction()
    if (!proof) return false

    turnstileToken.value = proof.token
    tencentCaptchaRandstr.value = proof.randstr
    return true
  }

  // ==================== Validation ====================

  function validateForm(): boolean {
    // Reset errors
    errors.email = ''
    errors.password = ''
    errors.turnstile = ''

    let isValid = true

    // Email validation
    if (!formData.email.trim()) {
      errors.email = t('auth.emailRequired')
      isValid = false
    } else if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(formData.email)) {
      errors.email = t('auth.invalidEmail')
      isValid = false
    }

    // Password validation
    if (!formData.password) {
      errors.password = t('auth.passwordRequired')
      isValid = false
    } else if (formData.password.length < 6) {
      errors.password = t('auth.passwordMinLength')
      isValid = false
    }

    // Turnstile validation
    if (turnstileEnabled.value && !turnstileToken.value) {
      errors.turnstile = t('auth.completeVerification')
      isValid = false
    }

    return isValid
  }

  // ==================== Form Handlers ====================

  async function handleLogin(): Promise<void> {
    // Clear previous error
    errorMessage.value = ''

    // Validate form
    if (!validateForm()) {
      return
    }

    if (!(await acquireActionProof())) {
      return
    }

    isLoading.value = true

    try {
      // Call auth store login（阿里云 captchaVerifyParam 复用 turnstile_token 字段）
      const response = await authStore.login({
        email: formData.email,
        password: formData.password,
        turnstile_token:
          turnstileEnabled.value || aliyunCaptchaEnabled.value ? turnstileToken.value : undefined,
        tencent_captcha_ticket: tencentCaptchaEnabled.value ? turnstileToken.value : undefined,
        tencent_captcha_randstr: tencentCaptchaEnabled.value ? tencentCaptchaRandstr.value : undefined,
      })

      // Check if 2FA is required
      if (isTotp2FARequired(response)) {
        const totpResponse = response as TotpLoginResponse
        totpTempToken.value = totpResponse.temp_token || ''
        totpUserEmailMasked.value = totpResponse.user_email_masked || ''
        show2FAModal.value = true
        isLoading.value = false
        return
      }

      // Show success toast
      clearAllAffiliateReferralCodes()
      appStore.showSuccess(t('auth.loginSuccess'))

      // Redirect to dashboard or intended route
      const redirectTo = (router.currentRoute.value.query.redirect as string) || '/dashboard'
      await router.push(redirectTo)
    } catch (error: unknown) {
      errorMessage.value = extractI18nErrorMessage(error, t, 'auth.errors', t('auth.loginFailed'))

      // Also show error toast
      appStore.showError(errorMessage.value)
    } finally {
      if (captchaEnabled.value) {
        resetCaptchaProof()
      }
      isLoading.value = false
    }
  }

  async function handleOAuthStart(request: OAuthLoginStart): Promise<void> {
    if (authActionDisabled.value) return

    if (!actionCaptchaEnabled.value) {
      window.location.href = buildOAuthLoginStartURL(request)
      return
    }

    isLoading.value = true
    try {
      const proof = await turnstileRef.value?.verifyAction()
      if (!proof) return

      const result = await startOAuthLogin(
        request,
        tencentCaptchaEnabled.value
          ? {
              tencent_captcha_ticket: proof.token,
              tencent_captcha_randstr: proof.randstr,
            }
          : { turnstile_token: proof.token },
      )
      window.location.href = result.authorize_url
    } catch (error: unknown) {
      errorMessage.value = extractI18nErrorMessage(error, t, 'auth.errors', t('auth.turnstileFailed'))
      appStore.showError(errorMessage.value)
    } finally {
      resetCaptchaProof()
      isLoading.value = false
    }
  }

  // ==================== 2FA Handlers ====================

  async function handle2FAVerify(code: string): Promise<void> {
    if (totpModalRef.value) {
      totpModalRef.value.setVerifying(true)
    }

    try {
      await authStore.login2FA(totpTempToken.value, code)

      // Close modal and show success
      show2FAModal.value = false
      clearAllAffiliateReferralCodes()
      appStore.showSuccess(t('auth.loginSuccess'))

      // Redirect to dashboard or intended route
      const redirectTo = (router.currentRoute.value.query.redirect as string) || '/dashboard'
      await router.push(redirectTo)
    } catch (error: unknown) {
      totpModalRef.value?.setError(error)
    }
  }

  function handle2FACancel(): void {
    show2FAModal.value = false
    totpTempToken.value = ''
    totpUserEmailMasked.value = ''
  }

  const $ = ui.bindings({
    t,
    backendModeEnabled,
    publicSettingsLoaded,
    registrationEnabled,
    handleLogin,
    authActionDisabled,
    errors,
    formData,
    passwordResetEnabled,
    turnstileEnabled,
    turnstileSiteKey,
    tencentCaptchaEnabled,
    tencentCaptchaAppId,
    tencentCaptchaRegion,
    aliyunCaptchaEnabled,
    aliyunCaptchaSceneId,
    aliyunCaptchaPrefix,
    aliyunCaptchaRegion,
    onTurnstileVerify,
    onTurnstileExpire,
    onTurnstileError,
    captchaEnabled,
    isLoading,
    turnstileToken,
    githubOAuthEnabled,
    googleOAuthEnabled,
    handleOAuthStart,
    showOAuthLogin,
    totpTempToken,
    totpUserEmailMasked,
    handle2FAVerify,
    handle2FACancel,
    show2FAModal,
  })

  return () => (
    <>
      <AuthLayout
        variant="login"
        slots={{
          footer: !$.backendModeEnabled && $.publicSettingsLoaded && $.registrationEnabled
            ? () => (
                <p>
                  {$.t('auth.dontHaveAccount')}{' '}
                  <RouterLink className="auth-link" to="/register">{$.t('auth.signUp')}</RouterLink>
                </p>
              )
            : undefined,
        }}
      >
        <h2 className="login-title text-2xl font-semibold text-foreground sm:text-3xl">{$.t('auth.welcomeBack')}</h2>
        <form className="auth-form" onSubmit={ui.event(['prevent'], $.handleLogin)}>
          <AuthField
            id="email"
            icon="mail"
            label={$.t('auth.emailLabel')}
            type="email"
            autoFocus
            autoComplete="email"
            required
            disabled={$.authActionDisabled}
            aria-invalid={Boolean($.errors.email)}
            placeholder={$.t('auth.emailPlaceholder')}
            value={$.formData.email}
            onChange={(event) => { $.formData.email = event.currentTarget.value }}
          />
          <AuthField
            id="password"
            icon="lock"
            label={$.t('auth.passwordLabel')}
            type="password"
            autoComplete="current-password"
            required
            disabled={$.authActionDisabled}
            aria-invalid={Boolean($.errors.password)}
            placeholder={$.t('auth.passwordPlaceholder')}
            value={$.formData.password}
            onChange={(event) => { $.formData.password = event.currentTarget.value }}
            action={$.passwordResetEnabled && !$.backendModeEnabled && (
              <RouterLink className="auth-link" to="/forgot-password">{$.t('auth.forgotPassword')}</RouterLink>
            )}
          />
          {$.captchaEnabled && (
            <TurnstileWidget
              ref={ctx.attach('turnstileRef', turnstileRef)}
              turnstileEnabled={$.turnstileEnabled}
              turnstileSiteKey={$.turnstileSiteKey}
              tencentEnabled={$.tencentCaptchaEnabled}
              tencentAppId={$.tencentCaptchaAppId}
              tencentRegion={$.tencentCaptchaRegion}
              aliyunEnabled={$.aliyunCaptchaEnabled}
              aliyunSceneId={$.aliyunCaptchaSceneId}
              aliyunPrefix={$.aliyunCaptchaPrefix}
              aliyunRegion={$.aliyunCaptchaRegion}
              onVerify={$.onTurnstileVerify}
              onExpire={$.onTurnstileExpire}
              onError={$.onTurnstileError}
            />
          )}
          <AuthSubmit
            icon="arrowRight"
            iconPosition="end"
            loading={$.isLoading}
            loadingText={$.t('auth.signingIn')}
            disabled={$.authActionDisabled || ($.turnstileEnabled && !$.turnstileToken)}
          >
            {$.t('auth.signIn')}
          </AuthSubmit>
        </form>
        {$.showOAuthLogin && (
          <div className="grid min-w-0 grid-cols-1 gap-3">
            <AuthDivider>{$.t('auth.oauthOrContinue')}</AuthDivider>
            <EmailOAuthButtons
              disabled={$.authActionDisabled}
              githubEnabled={$.githubOAuthEnabled}
              googleEnabled={$.googleOAuthEnabled}
              showDivider={false}
              onStart={$.handleOAuthStart}
            />
          </div>
        )}
      </AuthLayout>
      {$.show2FAModal && (
        <TotpLoginModal
          ref={ctx.attach('totpModalRef', totpModalRef)}
          tempToken={$.totpTempToken}
          userEmailMasked={$.totpUserEmailMasked}
          onVerify={$.handle2FAVerify}
          onCancel={$.handle2FACancel}
        />
      )}
    </>
  )
})
