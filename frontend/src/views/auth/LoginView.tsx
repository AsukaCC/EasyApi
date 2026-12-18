import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { computed, ref, reactive, onMounted, watch } from '@/ui/state'
import { useRouter } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import DingTalkOAuthSection from '@/components/auth/DingTalkOAuthSection'
import OidcOAuthSection from '@/components/auth/OidcOAuthSection'
import WechatOAuthSection from '@/components/auth/WechatOAuthSection'
import EmailOAuthButtons from '@/components/auth/EmailOAuthButtons'
import LoginAgreementPrompt from '@/components/auth/LoginAgreementPrompt'
import TotpLoginModal from '@/components/auth/TotpLoginModal'
import Icon from '@/components/icons/Icon'
import TurnstileWidget from '@/components/CaptchaChallenge'
import { useAuthStore, useAppStore } from '@/stores'
import {
  buildOAuthLoginStartURL,
  isTotp2FARequired,
  isWeChatWebOAuthEnabled,
  startOAuthLogin,
  type OAuthLoginStart,
} from '@/api/auth'
import type { ActionCaptchaRequestProof, LoginAgreementDocument, TotpLoginResponse } from '@/types'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { clearAllAffiliateReferralCodes } from '@/utils/oauthAffiliate'
import { RouterLink } from '@/router/navigation'
import './LoginView.css'

import * as ui from '@/ui/view'

export default ui.view('LoginView', [], [], [], (ctx) => {
  const { t } = useI18n()
  const LOGIN_AGREEMENT_STORAGE_KEY = 'easysub2api_login_agreement_consent'

  // ==================== Router & Stores ====================

  const router = useRouter()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  // ==================== State ====================

  const isLoading = ref<boolean>(false)
  const passkeyLoading = ref<boolean>(false)
  const errorMessage = ref<string>('')
  const showPassword = ref<boolean>(false)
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
  const dingtalkOAuthEnabled = ref<boolean>(false)
  const wechatOAuthEnabled = ref<boolean>(false)
  const backendModeEnabled = ref<boolean>(false)
  const oidcOAuthEnabled = ref<boolean>(false)
  const oidcOAuthProviderName = ref<string>('OIDC')
  const githubOAuthEnabled = ref<boolean>(false)
  const googleOAuthEnabled = ref<boolean>(false)
  const passwordResetEnabled = ref<boolean>(false)
  const passkeyEnabled = ref<boolean>(false)
  const loginAgreementEnabled = ref<boolean>(false)
  const loginAgreementMode = ref<'modal' | 'checkbox' | string>('modal')
  const loginAgreementUpdatedAt = ref<string>('')
  const loginAgreementRevision = ref<string>('')
  const loginAgreementDocuments = ref<LoginAgreementDocument[]>([])
  const agreementAccepted = ref<boolean>(false)
  const showAgreementModal = ref<boolean>(false)

  // Turnstile
  const turnstileRef = handleRef<React.ComponentRef<typeof TurnstileWidget> | null>(null)
  const turnstileToken = ref<string>('')
  const tencentCaptchaRandstr = ref<string>('')
  const aliyunCaptchaReady = computed(
    () =>
      aliyunCaptchaEnabled.value && Boolean(aliyunCaptchaSceneId.value) && Boolean(aliyunCaptchaPrefix.value),
  )
  // 动作触发式验证码（腾讯/阿里云）：提交、OAuth 启动、passkey 时弹窗验证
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

  const agreementGateActive = computed(() => loginAgreementEnabled.value && !agreementAccepted.value)

  const authActionDisabled = computed(
    () => isLoading.value || passkeyLoading.value || !publicSettingsLoaded.value || agreementGateActive.value,
  )

  const showPasskeyLogin = computed(
    () => passkeyEnabled.value && typeof window.PublicKeyCredential !== 'undefined',
  )

  const showOAuthLogin = computed(
    () =>
      !backendModeEnabled.value &&
      (dingtalkOAuthEnabled.value ||
        wechatOAuthEnabled.value ||
        oidcOAuthEnabled.value ||
        githubOAuthEnabled.value ||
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
      dingtalkOAuthEnabled.value = settings.dingtalk_oauth_enabled ?? false
      wechatOAuthEnabled.value = isWeChatWebOAuthEnabled(settings)
      backendModeEnabled.value = settings.backend_mode_enabled
      oidcOAuthEnabled.value = settings.oidc_oauth_enabled
      oidcOAuthProviderName.value = settings.oidc_oauth_provider_name || 'OIDC'
      githubOAuthEnabled.value = settings.github_oauth_enabled
      googleOAuthEnabled.value = settings.google_oauth_enabled
      backendModeEnabled.value = settings.backend_mode_enabled
      passwordResetEnabled.value = settings.password_reset_enabled
      passkeyEnabled.value = settings.passkey_enabled === true
      applyLoginAgreementSettings(settings)
    } catch (error) {
      console.error('Failed to load public settings:', error)
      loginAgreementEnabled.value = false
      agreementAccepted.value = true
    } finally {
      publicSettingsLoaded.value = true
    }
  })

  // ==================== Login Agreement ====================

  function applyLoginAgreementSettings(settings: {
    login_agreement_enabled?: boolean
    login_agreement_mode?: string
    login_agreement_updated_at?: string
    login_agreement_revision?: string
    login_agreement_documents?: LoginAgreementDocument[]
  }): void {
    const documents = Array.isArray(settings.login_agreement_documents)
      ? settings.login_agreement_documents.filter((doc) => doc.title?.trim())
      : []
    loginAgreementDocuments.value = documents
    loginAgreementEnabled.value = settings.login_agreement_enabled === true && documents.length > 0
    loginAgreementMode.value = settings.login_agreement_mode === 'checkbox' ? 'checkbox' : 'modal'
    loginAgreementUpdatedAt.value = settings.login_agreement_updated_at || ''
    loginAgreementRevision.value =
      settings.login_agreement_revision ||
      `${loginAgreementUpdatedAt.value}:${documents.map((doc) => `${doc.id}:${doc.title}`).join('|')}`

    agreementAccepted.value =
      !loginAgreementEnabled.value || hasAcceptedLoginAgreement(loginAgreementRevision.value)
    showAgreementModal.value =
      loginAgreementEnabled.value && !agreementAccepted.value && loginAgreementMode.value !== 'checkbox'
  }

  function hasAcceptedLoginAgreement(revision: string): boolean {
    if (!revision) {
      return false
    }
    try {
      const raw = localStorage.getItem(LOGIN_AGREEMENT_STORAGE_KEY)
      if (!raw) {
        return false
      }
      const parsed = JSON.parse(raw) as { revision?: string }
      return parsed.revision === revision
    } catch {
      return false
    }
  }

  function acceptLoginAgreement(): void {
    if (loginAgreementRevision.value) {
      localStorage.setItem(
        LOGIN_AGREEMENT_STORAGE_KEY,
        JSON.stringify({
          revision: loginAgreementRevision.value,
          accepted_at: new Date().toISOString(),
        }),
      )
    }
    agreementAccepted.value = true
    showAgreementModal.value = false
  }

  function rejectLoginAgreement(): void {
    localStorage.removeItem(LOGIN_AGREEMENT_STORAGE_KEY)
    agreementAccepted.value = false
    showAgreementModal.value = false
    appStore.showWarning(t('legal.loginAgreementPrompt.loginRejectedWarning'))
  }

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

    if (agreementGateActive.value) {
      appStore.showWarning(t('legal.loginAgreementPrompt.loginRequiredWarning'))
      if (loginAgreementMode.value !== 'checkbox') {
        showAgreementModal.value = true
      }
      return false
    }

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

  async function handlePasskeyLogin(): Promise<void> {
    if (agreementGateActive.value) {
      appStore.showWarning(t('legal.loginAgreementPrompt.loginRequiredWarning'))
      if (loginAgreementMode.value !== 'checkbox') {
        showAgreementModal.value = true
      }
      return
    }

    passkeyLoading.value = true
    try {
      let proof: ActionCaptchaRequestProof | undefined
      if (actionCaptchaEnabled.value) {
        const result = await turnstileRef.value?.verifyAction()
        if (!result) return
        proof = tencentCaptchaEnabled.value
          ? {
              tencent_captcha_ticket: result.token,
              tencent_captcha_randstr: result.randstr,
            }
          : { turnstile_token: result.token }
      }

      await authStore.loginWithPasskey(proof)
      clearAllAffiliateReferralCodes()
      appStore.showSuccess(t('auth.loginSuccess'))
      const redirectTo = (router.currentRoute.value.query.redirect as string) || '/dashboard'
      await router.push(redirectTo)
    } catch (error: unknown) {
      const fallback =
        error instanceof DOMException && error.name === 'NotAllowedError'
          ? t('auth.passkeyCancelled')
          : t('auth.passkeyFailed')
      errorMessage.value = extractI18nErrorMessage(error, t, 'auth.errors', fallback)
      appStore.showError(errorMessage.value)
    } finally {
      if (actionCaptchaEnabled.value) {
        resetCaptchaProof()
      }
      passkeyLoading.value = false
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
      const err = error as { message?: string; response?: { data?: { message?: string } } }
      const message = err.response?.data?.message || err.message || t('profile.totp.loginFailed')

      if (totpModalRef.value) {
        totpModalRef.value.setError(message)
        totpModalRef.value.setVerifying(false)
      }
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
    showPassword,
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
    agreementAccepted,
    loginAgreementDocuments,
    loginAgreementMode,
    loginAgreementUpdatedAt,
    showAgreementModal,
    acceptLoginAgreement,
    rejectLoginAgreement,
    loginAgreementEnabled,
    handlePasskeyLogin,
    passkeyLoading,
    showPasskeyLogin,
    githubOAuthEnabled,
    googleOAuthEnabled,
    handleOAuthStart,
    dingtalkOAuthEnabled,
    wechatOAuthEnabled,
    oidcOAuthProviderName,
    oidcOAuthEnabled,
    showOAuthLogin,
    totpTempToken,
    totpUserEmailMasked,
    handle2FAVerify,
    handle2FACancel,
    show2FAModal,
  })
  return () => (
    <>
      {
        <AuthLayout
          {...ui.props({
            'data-s-8d8cebf7c': '',
            slots: {
              ...(!$.backendModeEnabled && $.publicSettingsLoaded && $.registrationEnabled
                ? {
                    footer: () => (
                      <p data-s-8d8cebf7c="" className="views-auth-login-view__description-2">
                        {ui.text($.t('auth.dontHaveAccount'))}{' '}
                        {
                          <RouterLink
                            {...ui.props({
                              'data-s-8d8cebf7c': '',
                              to: '/register',
                              className: 'views-auth-login-view__router-link-2',
                            })}
                          >
                            {ui.text($.t('auth.signUp'))}
                          </RouterLink>
                        }
                      </p>
                    ),
                  }
                : {}),
            },
          })}
        >
          {
            <div data-s-8d8cebf7c="" className="views-auth-login-view__panel">
              {
                <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-2">
                  {
                    <h2 data-s-8d8cebf7c="" className="views-auth-login-view__heading">
                      {ui.text($.t('auth.welcomeBack'))}
                    </h2>
                  }
                  {
                    <p data-s-8d8cebf7c="" className="views-auth-login-view__description">
                      {ui.text($.t('auth.signInToAccount'))}
                    </p>
                  }
                </div>
              }
              {
                <form
                  {...ui.dom({
                    'data-s-8d8cebf7c': '',
                    onSubmit: ui.event(['prevent'], $.handleLogin),
                    className: 'views-auth-login-view__form',
                  })}
                >
                  {
                    <div data-s-8d8cebf7c="">
                      {
                        <label data-s-8d8cebf7c="" htmlFor="email" className="input-label">
                          {ui.text($.t('auth.emailLabel'))}
                        </label>
                      }
                      {
                        <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-3">
                          {
                            <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-4">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-8d8cebf7c': '',
                                    name: 'mail',
                                    size: 'md',
                                    className: 'views-auth-login-view__icon',
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-8d8cebf7c': '',
                                  id: 'email',
                                  type: 'email',
                                  required: true,
                                  autoFocus: true,
                                  autoComplete: 'email',
                                  disabled: $.authActionDisabled,
                                  className: [
                                    'views-auth-login-view__field input',
                                    {
                                      'input-error': $.errors.email,
                                    },
                                  ],
                                  placeholder: $.t('auth.emailPlaceholder'),
                                },
                                ui.control(
                                  'input',
                                  'email',
                                  $.formData.email,
                                  ($next: any) => {
                                    $.formData.email = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-8d8cebf7c="">
                      {
                        <label data-s-8d8cebf7c="" htmlFor="password" className="input-label">
                          {ui.text($.t('auth.passwordLabel'))}
                        </label>
                      }
                      {
                        <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-3">
                          {
                            <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-4">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-8d8cebf7c': '',
                                    name: 'lock',
                                    size: 'md',
                                    className: 'views-auth-login-view__icon',
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-8d8cebf7c': '',
                                  id: 'password',
                                  type: $.showPassword ? 'text' : 'password',
                                  required: true,
                                  autoComplete: 'current-password',
                                  disabled: $.authActionDisabled,
                                  className: [
                                    'views-auth-login-view__field-2 input',
                                    {
                                      'input-error': $.errors.password,
                                    },
                                  ],
                                  placeholder: $.t('auth.passwordPlaceholder'),
                                },
                                ui.control(
                                  'input',
                                  $.showPassword ? 'text' : 'password',
                                  $.formData.password,
                                  ($next: any) => {
                                    $.formData.password = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-8d8cebf7c': '',
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.showPassword = !$.showPassword
                                },
                                disabled: $.authActionDisabled,
                                className: 'views-auth-login-view__action',
                              })}
                            >
                              {$.showPassword ? (
                                <Icon {...ui.props({ 'data-s-8d8cebf7c': '', name: 'eyeOff', size: 'md' })} />
                              ) : (
                                <Icon {...ui.props({ 'data-s-8d8cebf7c': '', name: 'eye', size: 'md' })} />
                              )}
                            </LiquidButton>
                          }
                        </div>
                      }
                      {
                        <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-5">
                          {<span data-s-8d8cebf7c="" />}
                          {$.passwordResetEnabled && !$.backendModeEnabled ? (
                            <RouterLink
                              {...ui.props({
                                'data-s-8d8cebf7c': '',
                                to: '/forgot-password',
                                className: 'views-auth-login-view__router-link',
                              })}
                            >
                              {ui.text($.t('auth.forgotPassword'))}
                            </RouterLink>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                  {$.captchaEnabled ? (
                    <div data-s-8d8cebf7c="">
                      {
                        <TurnstileWidget
                          {...ui.props({
                            'data-s-8d8cebf7c': '',
                            ref: ctx.attach('turnstileRef', turnstileRef),
                            turnstileEnabled: $.turnstileEnabled,
                            turnstileSiteKey: $.turnstileSiteKey,
                            tencentEnabled: $.tencentCaptchaEnabled,
                            tencentAppId: $.tencentCaptchaAppId,
                            tencentRegion: $.tencentCaptchaRegion,
                            aliyunEnabled: $.aliyunCaptchaEnabled,
                            aliyunSceneId: $.aliyunCaptchaSceneId,
                            aliyunPrefix: $.aliyunCaptchaPrefix,
                            aliyunRegion: $.aliyunCaptchaRegion,
                            onVerify: $.onTurnstileVerify,
                            onExpire: $.onTurnstileExpire,
                            onError: $.onTurnstileError,
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-8d8cebf7c': '',
                        'aria-busy': $.isLoading,
                        type: 'submit',
                        disabled: $.authActionDisabled || ($.turnstileEnabled && !$.turnstileToken),
                        className: 'views-auth-login-view__action-2 btn btn-primary',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-8d8cebf7c': '',
                            loading: $.isLoading,
                            loadingText: $.t('auth.signingIn'),
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-8d8cebf7c': '',
                                name: 'login',
                                size: 'md',
                                className: 'views-auth-login-view__icon-3',
                              })}
                            />
                          }{' '}
                          {ui.text($.t('auth.signIn'))}
                        </LoadingButtonContent>
                      }
                    </LiquidButton>
                  }
                  {$.loginAgreementEnabled ? (
                    <LoginAgreementPrompt
                      {...ui.props({
                        'data-s-8d8cebf7c': '',
                        accepted: $.agreementAccepted,
                        documents: $.loginAgreementDocuments,
                        mode: $.loginAgreementMode,
                        updatedAt: $.loginAgreementUpdatedAt,
                        visible: $.showAgreementModal,
                        onAccept: $.acceptLoginAgreement,
                        onReject: $.rejectLoginAgreement,
                        onOpen: () => {
                          $.showAgreementModal = true
                        },
                      })}
                    />
                  ) : null}
                  {$.showPasskeyLogin || $.showOAuthLogin ? (
                    <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-6">
                      {
                        <div data-s-8d8cebf7c="" className="views-auth-login-view__panel-7">
                          {<div data-s-8d8cebf7c="" className="views-auth-login-view__panel-8" />}
                          {
                            <span data-s-8d8cebf7c="" className="views-auth-login-view__text">
                              {ui.text($.t('auth.oauthOrContinue'))}
                            </span>
                          }
                          {<div data-s-8d8cebf7c="" className="views-auth-login-view__panel-8" />}
                        </div>
                      }
                      {$.showPasskeyLogin ? (
                        <LiquidButton
                          {...ui.props({
                            'data-s-8d8cebf7c': '',
                            variant: 'outline',
                            'data-testid': 'passkey-login',
                            type: 'button',
                            className: 'views-auth-login-view__action-2 btn btn-secondary',
                            disabled: $.authActionDisabled,
                            onClick: $.handlePasskeyLogin,
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-8d8cebf7c': '',
                                name: 'key',
                                size: 'md',
                                className: 'views-auth-login-view__icon-3',
                              })}
                            />
                          }{' '}
                          {ui.text(
                            $.passkeyLoading ? $.t('auth.passkeySigningIn') : $.t('auth.passkeySignIn'),
                          )}
                        </LiquidButton>
                      ) : null}
                      {
                        <EmailOAuthButtons
                          {...ui.props({
                            'data-s-8d8cebf7c': '',
                            disabled: $.authActionDisabled,
                            githubEnabled: $.githubOAuthEnabled,
                            googleEnabled: $.googleOAuthEnabled,
                            showDivider: false,
                            onStart: $.handleOAuthStart,
                          })}
                        />
                      }
                      {$.dingtalkOAuthEnabled ? (
                        <DingTalkOAuthSection
                          {...ui.props({
                            'data-s-8d8cebf7c': '',
                            disabled: $.authActionDisabled,
                            showDivider: false,
                            onStart: $.handleOAuthStart,
                          })}
                        />
                      ) : null}
                      {$.wechatOAuthEnabled ? (
                        <WechatOAuthSection
                          {...ui.props({
                            'data-s-8d8cebf7c': '',
                            disabled: $.authActionDisabled,
                            showDivider: false,
                            onStart: $.handleOAuthStart,
                          })}
                        />
                      ) : null}
                      {$.oidcOAuthEnabled ? (
                        <OidcOAuthSection
                          {...ui.props({
                            'data-s-8d8cebf7c': '',
                            disabled: $.authActionDisabled,
                            providerName: $.oidcOAuthProviderName,
                            showDivider: false,
                            onStart: $.handleOAuthStart,
                          })}
                        />
                      ) : null}
                    </div>
                  ) : null}
                </form>
              }
            </div>
          }
        </AuthLayout>
      }
      {$.show2FAModal ? (
        <TotpLoginModal
          {...ui.props({
            'data-s-8d8cebf7c': '',
            ref: ctx.attach('totpModalRef', totpModalRef),
            tempToken: $.totpTempToken,
            userEmailMasked: $.totpUserEmailMasked,
            onVerify: $.handle2FAVerify,
            onCancel: $.handle2FACancel,
          })}
        />
      ) : null}
    </>
  )
})
