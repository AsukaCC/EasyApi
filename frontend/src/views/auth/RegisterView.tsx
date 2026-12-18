import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { computed, ref, reactive, onMounted, onUnmounted, watch } from '@/ui/state'
import { useRouter, useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import OidcOAuthSection from '@/components/auth/OidcOAuthSection'
import WechatOAuthSection from '@/components/auth/WechatOAuthSection'
import EmailOAuthButtons from '@/components/auth/EmailOAuthButtons'
import LoginAgreementPrompt from '@/components/auth/LoginAgreementPrompt'
import Icon from '@/components/icons/Icon'
import TurnstileWidget from '@/components/CaptchaChallenge'
import { useAuthStore, useAppStore } from '@/stores'
import {
  buildOAuthLoginStartURL,
  isWeChatWebOAuthEnabled,
  startOAuthLogin,
  type OAuthLoginStart,
  validatePromoCode,
} from '@/api/auth'
import { buildAuthErrorMessage } from '@/utils/authError'
import { extractApiErrorCode, extractI18nErrorMessage } from '@/utils/apiError'
import { formatPoints } from '@/utils/format'
import {
  formatRegistrationEmailSuffixWhitelistForMessage,
  isRegistrationEmailSuffixAllowed,
  normalizeRegistrationEmailSuffixWhitelist,
} from '@/utils/registrationEmailPolicy'
import {
  clearAffiliateReferralCode,
  loadAffiliateReferralCode,
  resolveAffiliateReferralCode,
} from '@/utils/oauthAffiliate'
import type { LoginAgreementDocument } from '@/types'
import { RouterLink } from '@/router/navigation'
import './RegisterView.css'

import * as ui from '@/ui/view'

export default ui.view('RegisterView', [], [], [], (ctx) => {
  const { t, locale } = useI18n()
  const LOGIN_AGREEMENT_STORAGE_KEY = 'easysub2api_login_agreement_consent'

  // ==================== Router & Stores ====================

  const router = useRouter()
  const route = useRoute()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  // ==================== State ====================

  const isLoading = ref<boolean>(false)
  const settingsLoaded = ref<boolean>(false)
  const errorMessage = ref<string>('')
  const showPassword = ref<boolean>(false)

  // Public settings
  const registrationEnabled = ref<boolean>(true)
  const emailVerifyEnabled = ref<boolean>(false)
  const promoCodeEnabled = ref<boolean>(true)
  const affiliateEnabled = ref<boolean>(false)
  const invitationCodeRequired = ref<boolean>(false)
  const turnstileEnabled = ref<boolean>(false)
  const turnstileSiteKey = ref<string>('')
  const tencentCaptchaEnabled = ref<boolean>(false)
  const tencentCaptchaAppId = ref<string>('')
  const tencentCaptchaRegion = ref<string>('cn')
  const aliyunCaptchaEnabled = ref<boolean>(false)
  const aliyunCaptchaSceneId = ref<string>('')
  const aliyunCaptchaPrefix = ref<string>('')
  const aliyunCaptchaRegion = ref<string>('cn')
  const siteName = ref<string>('EasySub2api')
  const wechatOAuthEnabled = ref<boolean>(false)
  const oidcOAuthEnabled = ref<boolean>(false)
  const oidcOAuthProviderName = ref<string>('OIDC')
  const githubOAuthEnabled = ref<boolean>(false)
  const googleOAuthEnabled = ref<boolean>(false)
  const registrationEmailSuffixWhitelist = ref<string[]>([])
  // 域名限量注册开关：开启时非白名单域名可注册 1 个账户（由后端判定），前端不做白名单预检。
  const emailDomainQuotaEnabled = ref<boolean>(false)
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
  // 动作触发式验证码（腾讯/阿里云）：提交、OAuth 启动时弹窗验证
  const actionCaptchaEnabled = computed(
    () => (tencentCaptchaEnabled.value && Boolean(tencentCaptchaAppId.value)) || aliyunCaptchaReady.value,
  )
  const captchaEnabled = computed(
    () => (turnstileEnabled.value && Boolean(turnstileSiteKey.value)) || actionCaptchaEnabled.value,
  )

  // Promo code validation
  const promoValidating = ref<boolean>(false)
  const promoValidation = reactive({
    valid: false,
    invalid: false,
    bonusAmount: null as number | null,
    message: '',
  })
  let promoValidateTimeout: ReturnType<typeof setTimeout> | null = null

  const formData = reactive({
    email: '',
    password: '',
    promo_code: '',
    aff_code: '',
  })

  const errors = reactive({
    email: '',
    password: '',
    affCode: '',
    turnstile: '',
  })

  const validationToastMessage = computed(
    () =>
      errors.email ||
      errors.password ||
      errors.affCode ||
      (promoValidation.invalid ? promoValidation.message : '') ||
      errors.turnstile ||
      '',
  )

  const showOAuthLogin = computed(
    () =>
      wechatOAuthEnabled.value ||
      oidcOAuthEnabled.value ||
      githubOAuthEnabled.value ||
      googleOAuthEnabled.value,
  )

  const agreementGateActive = computed(() => loginAgreementEnabled.value && !agreementAccepted.value)

  const registrationActionDisabled = computed(
    () => isLoading.value || !settingsLoaded.value || agreementGateActive.value,
  )

  watch(validationToastMessage, (value, previousValue) => {
    if (value && value !== previousValue) {
      appStore.showError(value)
    }
  })

  function syncAffiliateReferralCode(): string {
    const code = resolveAffiliateReferralCode(route.query.aff, route.query.aff_code)
    if (code) {
      formData.aff_code = code
    }
    return code
  }

  // ==================== Lifecycle ====================

  onMounted(async () => {
    syncAffiliateReferralCode()

    try {
      const settings = await appStore.fetchPublicSettings()
      if (!settings) {
        throw new Error('Failed to load public settings')
      }
      registrationEnabled.value = settings.registration_enabled
      emailVerifyEnabled.value = settings.email_verify_enabled
      promoCodeEnabled.value = settings.promo_code_enabled
      affiliateEnabled.value = settings.affiliate_enabled
      invitationCodeRequired.value = settings.invitation_code_enabled === true
      turnstileEnabled.value = settings.turnstile_enabled
      turnstileSiteKey.value = settings.turnstile_site_key || ''
      tencentCaptchaEnabled.value = settings.tencent_captcha_enabled === true
      tencentCaptchaAppId.value = settings.tencent_captcha_app_id || ''
      tencentCaptchaRegion.value = settings.tencent_captcha_region || 'cn'
      aliyunCaptchaEnabled.value = settings.aliyun_captcha_enabled === true
      aliyunCaptchaSceneId.value = settings.aliyun_captcha_scene_id || ''
      aliyunCaptchaPrefix.value = settings.aliyun_captcha_prefix || ''
      aliyunCaptchaRegion.value = settings.aliyun_captcha_region || 'cn'
      siteName.value = settings.site_name || 'EasySub2api'
      wechatOAuthEnabled.value = isWeChatWebOAuthEnabled(settings)
      oidcOAuthEnabled.value = settings.oidc_oauth_enabled
      oidcOAuthProviderName.value = settings.oidc_oauth_provider_name || 'OIDC'
      githubOAuthEnabled.value = settings.github_oauth_enabled
      googleOAuthEnabled.value = settings.google_oauth_enabled
      registrationEmailSuffixWhitelist.value = normalizeRegistrationEmailSuffixWhitelist(
        settings.registration_email_suffix_whitelist || [],
      )
      emailDomainQuotaEnabled.value = settings.registration_email_domain_quota_enabled === true
      applyLoginAgreementSettings(settings)

      // Read promo code from URL parameter only if promo code is enabled
      if (promoCodeEnabled.value) {
        const promoParam = route.query.promo as string
        if (promoParam) {
          formData.promo_code = promoParam
          // Validate the promo code from URL
          await validatePromoCodeDebounced(promoParam)
        }
      }
      syncAffiliateReferralCode()
    } catch (error) {
      console.error('Failed to load public settings:', error)
      loginAgreementEnabled.value = false
      agreementAccepted.value = true
    } finally {
      settingsLoaded.value = true
    }
  })

  watch(
    () => [route.query.aff, route.query.aff_code],
    () => {
      syncAffiliateReferralCode()
    },
  )

  onUnmounted(() => {
    if (promoValidateTimeout) {
      clearTimeout(promoValidateTimeout)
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
    appStore.showWarning(t('legal.loginAgreementPrompt.registerRejectedWarning'))
  }

  // ==================== Promo Code Validation ====================

  function handlePromoCodeInput(): void {
    const code = formData.promo_code.trim()

    // Clear previous validation
    promoValidation.valid = false
    promoValidation.invalid = false
    promoValidation.bonusAmount = null
    promoValidation.message = ''

    if (!code) {
      promoValidating.value = false
      return
    }

    // Debounce validation
    if (promoValidateTimeout) {
      clearTimeout(promoValidateTimeout)
    }

    promoValidateTimeout = setTimeout(() => {
      validatePromoCodeDebounced(code)
    }, 500)
  }

  async function validatePromoCodeDebounced(code: string): Promise<void> {
    if (!code.trim()) return

    promoValidating.value = true

    try {
      const result = await validatePromoCode(code)

      if (result.valid) {
        promoValidation.valid = true
        promoValidation.invalid = false
        promoValidation.bonusAmount = result.bonus_amount || 0
        promoValidation.message = ''
      } else {
        promoValidation.valid = false
        promoValidation.invalid = true
        promoValidation.bonusAmount = null
        // 根据错误码显示对应的翻译
        promoValidation.message = getPromoErrorMessage(result.error_code)
      }
    } catch (error) {
      console.error('Failed to validate promo code:', error)
      promoValidation.valid = false
      promoValidation.invalid = true
      promoValidation.message = t('auth.promoCodeInvalid')
    } finally {
      promoValidating.value = false
    }
  }

  function getPromoErrorMessage(errorCode?: string): string {
    switch (errorCode) {
      case 'PROMO_CODE_NOT_FOUND':
        return t('auth.promoCodeNotFound')
      case 'PROMO_CODE_EXPIRED':
        return t('auth.promoCodeExpired')
      case 'PROMO_CODE_DISABLED':
        return t('auth.promoCodeDisabled')
      case 'PROMO_CODE_MAX_USED':
        return t('auth.promoCodeMaxUsed')
      case 'PROMO_CODE_ALREADY_USED':
        return t('auth.promoCodeAlreadyUsed')
      default:
        return t('auth.promoCodeInvalid')
    }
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

  async function handleOAuthStart(request: OAuthLoginStart): Promise<void> {
    if (registrationActionDisabled.value) return

    if (invitationCodeRequired.value && !formData.aff_code.trim()) {
      errors.affCode = t('auth.invitationCodeRequired')
      appStore.showError(errors.affCode)
      return
    }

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

  // ==================== Validation ====================

  function validateEmail(email: string): boolean {
    const emailRegex = /^[^\s@]+@[^\s@]+\.[^\s@]+$/
    return emailRegex.test(email)
  }

  function buildEmailSuffixNotAllowedMessage(): string {
    const normalizedWhitelist = normalizeRegistrationEmailSuffixWhitelist(
      registrationEmailSuffixWhitelist.value,
    )
    if (normalizedWhitelist.length === 0) {
      return t('auth.emailSuffixNotAllowed')
    }
    const separator = String(locale.value || '')
      .toLowerCase()
      .startsWith('zh')
      ? '、'
      : ', '
    return t('auth.emailSuffixNotAllowedWithAllowed', {
      suffixes: formatRegistrationEmailSuffixWhitelistForMessage(normalizedWhitelist, {
        separator,
        more: (count) => t('auth.emailSuffixAllowedMore', { count }),
      }),
    })
  }

  function validateForm(): boolean {
    // Reset errors
    errors.email = ''
    errors.password = ''
    errors.affCode = ''
    errors.turnstile = ''

    let isValid = true

    if (agreementGateActive.value) {
      appStore.showWarning(t('legal.loginAgreementPrompt.registerRequiredWarning'))
      if (loginAgreementMode.value !== 'checkbox') {
        showAgreementModal.value = true
      }
      return false
    }

    // Email validation
    if (!formData.email.trim()) {
      errors.email = t('auth.emailRequired')
      isValid = false
    } else if (!validateEmail(formData.email)) {
      errors.email = t('auth.invalidEmail')
      isValid = false
    } else if (
      !emailDomainQuotaEnabled.value &&
      !isRegistrationEmailSuffixAllowed(formData.email, registrationEmailSuffixWhitelist.value)
    ) {
      // 域名限量注册关闭时保持严格白名单预检；开启时交给后端按域名额度判定
      errors.email = buildEmailSuffixNotAllowedMessage()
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

    if (invitationCodeRequired.value) {
      const affiliateCode = formData.aff_code.trim() || loadAffiliateReferralCode()
      if (!affiliateCode) {
        errors.affCode = t('auth.invitationCodeRequired')
        isValid = false
      }
    }

    // Turnstile validation
    if (turnstileEnabled.value && !turnstileToken.value) {
      errors.turnstile = t('auth.completeVerification')
      isValid = false
    }

    return isValid
  }

  // ==================== Form Handlers ====================

  async function handleRegister(): Promise<void> {
    // Clear previous error
    errorMessage.value = ''

    // Validate form
    if (!validateForm()) {
      return
    }

    // Check promo code validation status
    if (formData.promo_code.trim()) {
      // If promo code is being validated, wait
      if (promoValidating.value) {
        errorMessage.value = t('auth.promoCodeValidating')
        return
      }
      // If promo code is invalid, block submission
      if (promoValidation.invalid) {
        errorMessage.value = t('auth.promoCodeInvalidCannotRegister')
        return
      }
    }

    if (!(await acquireActionProof())) {
      return
    }

    isLoading.value = true

    try {
      const affCode = formData.aff_code.trim() || loadAffiliateReferralCode()
      if (affCode) {
        formData.aff_code = affCode
      }

      // If email verification is enabled, redirect to verification page
      if (emailVerifyEnabled.value) {
        // Store registration data in sessionStorage
        sessionStorage.setItem(
          'register_data',
          JSON.stringify({
            email: formData.email,
            password: formData.password,
            turnstile_token:
              turnstileEnabled.value || aliyunCaptchaEnabled.value ? turnstileToken.value : undefined,
            tencent_captcha_ticket: tencentCaptchaEnabled.value ? turnstileToken.value : undefined,
            tencent_captcha_randstr: tencentCaptchaEnabled.value ? tencentCaptchaRandstr.value : undefined,
            promo_code: formData.promo_code || undefined,
            ...(affCode ? { aff_code: affCode } : {}),
          }),
        )

        // Navigate to email verification page
        await router.push('/email-verify')
        return
      }

      // Otherwise, directly register
      await authStore.register({
        email: formData.email,
        password: formData.password,
        turnstile_token:
          turnstileEnabled.value || aliyunCaptchaEnabled.value ? turnstileToken.value : undefined,
        tencent_captcha_ticket: tencentCaptchaEnabled.value ? turnstileToken.value : undefined,
        tencent_captcha_randstr: tencentCaptchaEnabled.value ? tencentCaptchaRandstr.value : undefined,
        promo_code: formData.promo_code || undefined,
        ...(affCode ? { aff_code: affCode } : {}),
      })
      clearAffiliateReferralCode()

      // Show success toast
      appStore.showSuccess(t('auth.accountCreatedSuccess', { siteName: siteName.value }))

      // Redirect to dashboard
      await router.push('/dashboard')
    } catch (error: unknown) {
      // Handle registration error
      errorMessage.value = buildRegistrationErrorMessage(error, t('auth.registrationFailed'))

      // Also show error toast
      appStore.showError(errorMessage.value)
    } finally {
      if (captchaEnabled.value) {
        resetCaptchaProof()
      }
      isLoading.value = false
    }
  }

  function buildRegistrationErrorMessage(error: unknown, fallback: string): string {
    const code = extractApiErrorCode(error)
    if (code === 'EMAIL_DOMAIN_REGISTRATION_LIMIT') {
      return t('auth.emailDomainRegistrationLimit')
    }
    if (code === 'INVITATION_CODE_REQUIRED') {
      return t('auth.invitationCodeRequired')
    }
    if (
      code === 'INVITATION_CODE_INVALID' ||
      code === 'AFFILIATE_CODE_INVALID' ||
      code === 'AFFILIATE_INVITER_UNAVAILABLE'
    ) {
      return t('auth.invitationCodeInvalidCannotRegister')
    }
    if (extractApiErrorCode(error) === 'EMAIL_BLOCKED') {
      return t('auth.errors.EMAIL_BLOCKED')
    }
    return buildAuthErrorMessage(error, { fallback })
  }

  const $ = ui.bindings({
    t,
    siteName,
    registrationEnabled,
    settingsLoaded,
    handleRegister,
    registrationActionDisabled,
    errors,
    formData,
    showPassword,
    invitationCodeRequired,
    affiliateEnabled,
    promoValidation,
    handlePromoCodeInput,
    promoValidating,
    formatPoints,
    promoCodeEnabled,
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
    agreementAccepted,
    loginAgreementDocuments,
    loginAgreementMode,
    loginAgreementUpdatedAt,
    showAgreementModal,
    acceptLoginAgreement,
    rejectLoginAgreement,
    loginAgreementEnabled,
    isLoading,
    turnstileToken,
    emailVerifyEnabled,
    githubOAuthEnabled,
    googleOAuthEnabled,
    handleOAuthStart,
    wechatOAuthEnabled,
    oidcOAuthProviderName,
    oidcOAuthEnabled,
    showOAuthLogin,
  })
  return () => (
    <AuthLayout
      {...ui.props({
        'data-s-0d297e62f': '',
        slots: {
          footer: () => (
            <p data-s-0d297e62f="" className="views-auth-register-view__description-3">
              {ui.text($.t('auth.alreadyHaveAccount'))}{' '}
              {
                <RouterLink
                  {...ui.props({
                    'data-s-0d297e62f': '',
                    to: '/login',
                    className: 'views-auth-register-view__router-link',
                  })}
                >
                  {ui.text($.t('auth.signIn'))}
                </RouterLink>
              }
            </p>
          ),
        },
      })}
    >
      {
        <div data-s-0d297e62f="" className="views-auth-register-view__panel">
          {
            <div data-s-0d297e62f="" className="views-auth-register-view__panel-2">
              {
                <h2 data-s-0d297e62f="" className="views-auth-register-view__heading">
                  {ui.text($.t('auth.createAccount'))}
                </h2>
              }
              {
                <p data-s-0d297e62f="" className="views-auth-register-view__description">
                  {ui.text(
                    $.t('auth.signUpToStart', {
                      siteName: $.siteName,
                    }),
                  )}
                </p>
              }
            </div>
          }
          {!$.registrationEnabled && $.settingsLoaded ? (
            <div data-s-0d297e62f="" className="views-auth-register-view__panel-3">
              {
                <div data-s-0d297e62f="" className="views-auth-register-view__panel-4">
                  {
                    <div data-s-0d297e62f="" className="views-auth-register-view__panel-5">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-0d297e62f': '',
                            name: 'exclamationCircle',
                            size: 'md',
                            className: 'views-auth-register-view__icon',
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <p data-s-0d297e62f="" className="views-auth-register-view__description-2">
                      {ui.text($.t('auth.registrationDisabled'))}
                    </p>
                  }
                </div>
              }
            </div>
          ) : (
            <form
              {...ui.dom({
                'data-s-0d297e62f': '',
                onSubmit: ui.event(['prevent'], $.handleRegister),
                className: 'views-auth-register-view__form',
              })}
            >
              {
                <div data-s-0d297e62f="">
                  {
                    <label data-s-0d297e62f="" htmlFor="email" className="input-label">
                      {ui.text($.t('auth.emailLabel'))}
                    </label>
                  }
                  {
                    <div data-s-0d297e62f="" className="views-auth-register-view__panel-6">
                      {
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                name: 'mail',
                                size: 'md',
                                className: 'views-auth-register-view__icon-2',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-0d297e62f': '',
                              id: 'email',
                              type: 'email',
                              required: true,
                              autoFocus: true,
                              autoComplete: 'email',
                              disabled: $.registrationActionDisabled,
                              className: [
                                'views-auth-register-view__field input',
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
                <div data-s-0d297e62f="">
                  {
                    <label data-s-0d297e62f="" htmlFor="password" className="input-label">
                      {ui.text($.t('auth.passwordLabel'))}
                    </label>
                  }
                  {
                    <div data-s-0d297e62f="" className="views-auth-register-view__panel-6">
                      {
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                name: 'lock',
                                size: 'md',
                                className: 'views-auth-register-view__icon-2',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-0d297e62f': '',
                              id: 'password',
                              type: $.showPassword ? 'text' : 'password',
                              required: true,
                              autoComplete: 'new-password',
                              disabled: $.registrationActionDisabled,
                              className: [
                                'views-auth-register-view__field-2 input',
                                {
                                  'input-error': $.errors.password,
                                },
                              ],
                              placeholder: $.t('auth.createPasswordPlaceholder'),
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
                            'data-s-0d297e62f': '',
                            variant: 'ghost',
                            type: 'button',
                            disabled: $.registrationActionDisabled,
                            onClick: () => {
                              $.showPassword = !$.showPassword
                            },
                            className: 'views-auth-register-view__action',
                          })}
                        >
                          {$.showPassword ? (
                            <Icon {...ui.props({ 'data-s-0d297e62f': '', name: 'eyeOff', size: 'md' })} />
                          ) : (
                            <Icon {...ui.props({ 'data-s-0d297e62f': '', name: 'eye', size: 'md' })} />
                          )}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <p data-s-0d297e62f="" className="input-hint">
                      {ui.text($.t('auth.passwordHint'))}
                    </p>
                  }
                </div>
              }
              {$.affiliateEnabled || $.invitationCodeRequired ? (
                <div
                  {...ui.dom({
                    'data-s-0d297e62f': '',
                    'data-testid': $.invitationCodeRequired
                      ? 'invitation-code-field'
                      : 'affiliate-invitation-field',
                  })}
                >
                  {
                    <label
                      {...ui.dom({
                        'data-s-0d297e62f': '',
                        htmlFor: $.invitationCodeRequired ? 'invitation_code' : 'affiliate_code',
                        className: 'input-label',
                      })}
                    >
                      {ui.text($.t('auth.invitationCodeLabel'))}{' '}
                      {!$.invitationCodeRequired ? (
                        <span data-s-0d297e62f="" className="views-auth-register-view__text-2">
                          {' ('}
                          {ui.text($.t('common.optional'))}
                          {') '}
                        </span>
                      ) : null}
                    </label>
                  }
                  {
                    <div data-s-0d297e62f="" className="views-auth-register-view__panel-6">
                      {
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                name: 'key',
                                size: 'md',
                                className: 'views-auth-register-view__icon-2',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-0d297e62f': '',
                              id: $.invitationCodeRequired ? 'invitation_code' : 'affiliate_code',
                              type: 'text',
                              required: $.invitationCodeRequired,
                              disabled: $.registrationActionDisabled,
                              className: [
                                'views-auth-register-view__field input',
                                {
                                  'input-error': $.errors.affCode,
                                },
                              ],
                              'aria-invalid': Boolean($.errors.affCode),
                              placeholder: $.t('auth.invitationCodePlaceholder'),
                            },
                            ui.control(
                              'input',
                              'text',
                              $.formData.aff_code,
                              ($next: any) => {
                                $.formData.aff_code = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {$.errors.affCode ? (
                    <p data-s-0d297e62f="" className="input-error-message" role="alert">
                      {ui.text($.errors.affCode)}
                    </p>
                  ) : null}
                </div>
              ) : null}
              {$.promoCodeEnabled ? (
                <div data-s-0d297e62f="">
                  {
                    <label data-s-0d297e62f="" htmlFor="promo_code" className="input-label">
                      {ui.text($.t('auth.promoCodeLabel'))}{' '}
                      {
                        <span data-s-0d297e62f="" className="views-auth-register-view__text-2">
                          {'('}
                          {ui.text($.t('common.optional'))}
                          {')'}
                        </span>
                      }
                    </label>
                  }
                  {
                    <div data-s-0d297e62f="" className="views-auth-register-view__panel-6">
                      {
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                name: 'gift',
                                size: 'md',
                                className: $.promoValidation.valid
                                  ? 'views-auth-register-view__icon-4'
                                  : 'views-auth-register-view__icon-2',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-0d297e62f': '',
                              id: 'promo_code',
                              type: 'text',
                              disabled: $.registrationActionDisabled,
                              className: [
                                'views-auth-register-view__field-3 input',
                                {
                                  'views-auth-register-view__field-4': $.promoValidation.valid,
                                  'views-auth-register-view__field-5': $.promoValidation.invalid,
                                },
                              ],
                              placeholder: $.t('auth.promoCodePlaceholder'),
                              onInput: $.handlePromoCodeInput,
                            },
                            ui.control(
                              'input',
                              'text',
                              $.formData.promo_code,
                              ($next: any) => {
                                $.formData.promo_code = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {$.promoValidating ? (
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-8">
                          {
                            <LoadingSpinner
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                size: 'sm',
                                color: 'inherit',
                                decorative: true,
                              })}
                            />
                          }
                        </div>
                      ) : $.promoValidation.valid ? (
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-8">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                name: 'checkCircle',
                                size: 'md',
                                className: 'views-auth-register-view__icon-4',
                              })}
                            />
                          }
                        </div>
                      ) : $.promoValidation.invalid ? (
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-8">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                name: 'exclamationCircle',
                                size: 'md',
                                className: 'views-auth-register-view__icon-5',
                              })}
                            />
                          }
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <ui.Transition {...ui.props({ 'data-s-0d297e62f': '', name: 'fade' })}>
                      {$.promoValidation.valid ? (
                        <div data-s-0d297e62f="" className="views-auth-register-view__panel-9">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-0d297e62f': '',
                                name: 'gift',
                                size: 'sm',
                                className: 'views-auth-register-view__icon-6',
                              })}
                            />
                          }
                          {
                            <span data-s-0d297e62f="" className="views-auth-register-view__text">
                              {ui.text(
                                $.t('auth.promoCodeValid', {
                                  amount: $.formatPoints($.promoValidation.bonusAmount),
                                }),
                              )}
                            </span>
                          }
                        </div>
                      ) : null}
                    </ui.Transition>
                  }
                </div>
              ) : null}
              {$.captchaEnabled ? (
                <div data-s-0d297e62f="" data-testid="registration-turnstile">
                  {
                    <TurnstileWidget
                      {...ui.props({
                        'data-s-0d297e62f': '',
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
              {$.loginAgreementEnabled ? (
                <LoginAgreementPrompt
                  {...ui.props({
                    'data-s-0d297e62f': '',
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
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-0d297e62f': '',
                    'aria-busy': $.isLoading,
                    type: 'submit',
                    disabled: $.registrationActionDisabled || ($.turnstileEnabled && !$.turnstileToken),
                    className: 'views-auth-register-view__action-2 btn btn-primary',
                  })}
                >
                  {
                    <LoadingButtonContent
                      {...ui.props({
                        'data-s-0d297e62f': '',
                        loading: $.isLoading,
                        loadingText: $.t('auth.processing'),
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-0d297e62f': '',
                            name: 'userPlus',
                            size: 'md',
                            className: 'views-auth-register-view__icon-8',
                          })}
                        />
                      }{' '}
                      {ui.text($.emailVerifyEnabled ? $.t('auth.continue') : $.t('auth.createAccount'))}
                    </LoadingButtonContent>
                  }
                </LiquidButton>
              }
            </form>
          )}
          {$.showOAuthLogin ? (
            <div data-s-0d297e62f="" className="views-auth-register-view__panel-10">
              {
                <div data-s-0d297e62f="" className="views-auth-register-view__panel-11">
                  {<div data-s-0d297e62f="" className="views-auth-register-view__panel-12" />}
                  {
                    <span data-s-0d297e62f="" className="views-auth-register-view__text-3">
                      {ui.text($.t('auth.oauthOrContinue'))}
                    </span>
                  }
                  {<div data-s-0d297e62f="" className="views-auth-register-view__panel-12" />}
                </div>
              }
              {
                <EmailOAuthButtons
                  {...ui.props({
                    'data-s-0d297e62f': '',
                    disabled: $.registrationActionDisabled,
                    affCode: $.formData.aff_code,
                    promoCode: $.formData.promo_code,
                    githubEnabled: $.githubOAuthEnabled,
                    googleEnabled: $.googleOAuthEnabled,
                    showDivider: false,
                    onStart: $.handleOAuthStart,
                  })}
                />
              }
              {$.wechatOAuthEnabled ? (
                <WechatOAuthSection
                  {...ui.props({
                    'data-s-0d297e62f': '',
                    disabled: $.registrationActionDisabled,
                    affCode: $.formData.aff_code,
                    promoCode: $.formData.promo_code,
                    showDivider: false,
                    onStart: $.handleOAuthStart,
                  })}
                />
              ) : null}
              {$.oidcOAuthEnabled ? (
                <OidcOAuthSection
                  {...ui.props({
                    'data-s-0d297e62f': '',
                    disabled: $.registrationActionDisabled,
                    providerName: $.oidcOAuthProviderName,
                    affCode: $.formData.aff_code,
                    promoCode: $.formData.promo_code,
                    showDivider: false,
                    onStart: $.handleOAuthStart,
                  })}
                />
              ) : null}
            </div>
          ) : null}
        </div>
      }
    </AuthLayout>
  )
})
