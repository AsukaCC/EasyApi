import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { computed, ref, onMounted, onUnmounted, watch } from '@/ui/state'
import { useRouter } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import Icon from '@/components/icons/Icon'
import TurnstileWidget from '@/components/CaptchaChallenge'
import { useAuthStore, useAppStore } from '@/stores'
import {
  persistOAuthTokenContext,
  isOAuthLoginCompletion,
  type PendingOAuthSendVerifyCodeResponse,
  sendPendingOAuthVerifyCode,
  sendVerifyCode,
} from '@/api/auth'
import { apiClient } from '@/api/client'
import { buildAuthErrorMessage } from '@/utils/authError'
import { extractApiErrorCode } from '@/utils/apiError'
import {
  formatRegistrationEmailSuffixWhitelistForMessage,
  isRegistrationEmailSuffixAllowed,
  normalizeRegistrationEmailSuffixWhitelist,
} from '@/utils/registrationEmailPolicy'
import {
  clearAllAffiliateReferralCodes,
  loadAffiliateReferralCode,
  oauthAffiliatePayload,
} from '@/utils/oauthAffiliate'
import './EmailVerifyView.css'

import * as ui from '@/ui/view'

export default ui.view('EmailVerifyView', [], [], [], (ctx) => {
  const { t, locale } = useI18n()

  // ==================== Router & Stores ====================

  const router = useRouter()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  // ==================== State ====================

  const isLoading = ref<boolean>(false)
  const isSendingCode = ref<boolean>(false)
  const errorMessage = ref<string>('')
  const codeSent = ref<boolean>(false)
  const verifyCode = ref<string>('')
  const countdown = ref<number>(0)
  let countdownTimer: ReturnType<typeof setInterval> | null = null

  // Registration data from sessionStorage
  type PendingAuthTokenField = 'pending_auth_token' | 'pending_oauth_token'
  type PendingAuthSessionSummary = {
    token: string
    token_field: PendingAuthTokenField
    provider: string
    redirect?: string
  }
  type PendingOAuthCreateAccountResponse = {
    auth_result?: string
    access_token: string
    refresh_token?: string
    expires_in?: number
    token_type?: string
    provider?: string
    redirect?: string
  }

  const email = ref<string>('')
  const password = ref<string>('')
  const initialTurnstileToken = ref<string>('')
  const initialTencentCaptchaRandstr = ref<string>('')
  const promoCode = ref<string>('')
  const invitationCode = ref<string>('')
  const affCode = ref<string>('')
  const pendingAuthToken = ref<string>('')
  const pendingAuthTokenField = ref<PendingAuthTokenField>('pending_auth_token')
  const pendingProvider = ref<string>('')
  const pendingRedirect = ref<string>('')
  const pendingAdoptionDecision = ref<{
    adoptDisplayName?: boolean
    adoptAvatar?: boolean
  } | null>(null)
  const hasRegisterData = ref<boolean>(false)

  // Public settings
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
  const registrationEmailSuffixWhitelist = ref<string[]>([])
  // 域名限量注册开关：开启时非白名单域名可注册 1 个账户（由后端判定），前端不做白名单预检。
  const emailDomainQuotaEnabled = ref<boolean>(false)

  // Turnstile for resend
  const turnstileRef = handleRef<React.ComponentRef<typeof TurnstileWidget> | null>(null)
  const createAccountTurnstileRef = handleRef<React.ComponentRef<typeof TurnstileWidget> | null>(null)
  const resendTurnstileToken = ref<string>('')
  const resendTencentCaptchaRandstr = ref<string>('')
  const createAccountTurnstileToken = ref<string>('')
  const createAccountTencentCaptchaRandstr = ref<string>('')
  const showResendTurnstile = ref<boolean>(false)
  const aliyunCaptchaReady = computed(
    () =>
      aliyunCaptchaEnabled.value && Boolean(aliyunCaptchaSceneId.value) && Boolean(aliyunCaptchaPrefix.value),
  )
  // 动作触发式验证码（腾讯/阿里云）：重发验证码、创建账号时弹窗验证
  const actionCaptchaEnabled = computed(
    () => (tencentCaptchaEnabled.value && Boolean(tencentCaptchaAppId.value)) || aliyunCaptchaReady.value,
  )
  const captchaEnabled = computed(
    () => (turnstileEnabled.value && Boolean(turnstileSiteKey.value)) || actionCaptchaEnabled.value,
  )

  const errors = ref({
    code: '',
    turnstile: '',
  })

  const validationToastMessage = computed(() => errors.value.code || errors.value.turnstile || '')
  const pendingOAuthCreateTurnstileRequired = computed(() => isPendingOAuthFlow() && turnstileEnabled.value)
  const pendingOAuthCreateCaptchaEnabled = computed(() => isPendingOAuthFlow() && captchaEnabled.value)

  watch(validationToastMessage, (value, previousValue) => {
    if (value && value !== previousValue) {
      appStore.showError(value)
    }
  })

  // ==================== Lifecycle ====================

  onMounted(async () => {
    const activePendingSession = authStore.pendingAuthSession as PendingAuthSessionSummary | null

    // Load registration data from sessionStorage
    const registerDataStr = sessionStorage.getItem('register_data')
    if (registerDataStr) {
      try {
        const registerData = JSON.parse(registerDataStr)
        email.value = registerData.email || ''
        password.value = registerData.password || ''
        initialTurnstileToken.value =
          registerData.tencent_captcha_ticket || registerData.turnstile_token || ''
        initialTencentCaptchaRandstr.value = registerData.tencent_captcha_randstr || ''
        promoCode.value = registerData.promo_code || ''
        invitationCode.value = registerData.invitation_code || ''
        affCode.value = registerData.aff_code || loadAffiliateReferralCode()
        pendingAuthToken.value = registerData.pending_auth_token || activePendingSession?.token || ''
        pendingAuthTokenField.value =
          registerData.pending_auth_token_field || activePendingSession?.token_field || 'pending_auth_token'
        pendingProvider.value = registerData.pending_provider || activePendingSession?.provider || ''
        pendingRedirect.value = registerData.pending_redirect || activePendingSession?.redirect || ''
        pendingAdoptionDecision.value = registerData.pending_adoption_decision
          ? {
              adoptDisplayName: registerData.pending_adoption_decision.adopt_display_name === true,
              adoptAvatar: registerData.pending_adoption_decision.adopt_avatar === true,
            }
          : null
        hasRegisterData.value = !!(email.value && password.value)
      } catch {
        hasRegisterData.value = false
      }
    } else if (activePendingSession) {
      pendingAuthToken.value = activePendingSession.token
      pendingAuthTokenField.value = activePendingSession.token_field
      pendingProvider.value = activePendingSession.provider
      pendingRedirect.value = activePendingSession.redirect || ''
    }

    // Load public settings
    try {
      const settings = await appStore.fetchPublicSettings()
      if (!settings) {
        throw new Error('Failed to load public settings')
      }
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
      registrationEmailSuffixWhitelist.value = normalizeRegistrationEmailSuffixWhitelist(
        settings.registration_email_suffix_whitelist || [],
      )
      emailDomainQuotaEnabled.value = settings.registration_email_domain_quota_enabled === true
    } catch (error) {
      console.error('Failed to load public settings:', error)
    }

    // Auto-send verification code if we have valid data
    if (hasRegisterData.value) {
      await sendCode()
    }
  })

  onUnmounted(() => {
    if (countdownTimer) {
      clearInterval(countdownTimer)
      countdownTimer = null
    }
  })

  // ==================== Countdown ====================

  function startCountdown(seconds: number): void {
    countdown.value = seconds

    if (countdownTimer) {
      clearInterval(countdownTimer)
    }

    countdownTimer = setInterval(() => {
      if (countdown.value > 0) {
        countdown.value--
      } else {
        if (countdownTimer) {
          clearInterval(countdownTimer)
          countdownTimer = null
        }
      }
    }, 1000)
  }

  // ==================== Turnstile Handlers ====================

  function onTurnstileVerify(token: string, randstr = ''): void {
    resendTurnstileToken.value = token
    resendTencentCaptchaRandstr.value = randstr
    errors.value.turnstile = ''
  }

  function onTurnstileExpire(): void {
    resendTurnstileToken.value = ''
    resendTencentCaptchaRandstr.value = ''
    errors.value.turnstile = t('auth.turnstileExpired')
  }

  function onTurnstileError(): void {
    resendTurnstileToken.value = ''
    resendTencentCaptchaRandstr.value = ''
    errors.value.turnstile = t('auth.turnstileFailed')
  }

  function onCreateAccountTurnstileVerify(token: string, randstr = ''): void {
    createAccountTurnstileToken.value = token
    createAccountTencentCaptchaRandstr.value = randstr
    errors.value.turnstile = ''
  }

  function onCreateAccountTurnstileExpire(): void {
    createAccountTurnstileToken.value = ''
    createAccountTencentCaptchaRandstr.value = ''
    errors.value.turnstile = t('auth.turnstileExpired')
  }

  function onCreateAccountTurnstileError(): void {
    createAccountTurnstileToken.value = ''
    createAccountTencentCaptchaRandstr.value = ''
    errors.value.turnstile = t('auth.turnstileFailed')
  }

  function resetCreateAccountTurnstile(): void {
    createAccountTurnstileToken.value = ''
    createAccountTencentCaptchaRandstr.value = ''
    createAccountTurnstileRef.value?.reset()
  }

  async function acquireResendActionProof(): Promise<boolean> {
    if (!actionCaptchaEnabled.value) return true

    const proof = await turnstileRef.value?.verifyAction()
    if (!proof) return false

    resendTurnstileToken.value = proof.token
    resendTencentCaptchaRandstr.value = proof.randstr
    return true
  }

  async function acquireCreateAccountActionProof(): Promise<boolean> {
    if (!isPendingOAuthFlow() || !actionCaptchaEnabled.value) return true

    const proof = await createAccountTurnstileRef.value?.verifyAction()
    if (!proof) return false

    createAccountTurnstileToken.value = proof.token
    createAccountTencentCaptchaRandstr.value = proof.randstr
    return true
  }

  function isPendingOAuthFlow(): boolean {
    return Boolean(pendingProvider.value.trim())
  }

  // 域名限量注册开启时交由后端按额度判定；pending OAuth / 换绑流程沿用后端策略，前端不预检。
  function shouldBypassRegistrationEmailPolicy(): boolean {
    return emailDomainQuotaEnabled.value || isPendingOAuthFlow() || Boolean(pendingAuthToken.value.trim())
  }

  function resolvePendingOAuthCallbackRoute(provider: string): string {
    switch (provider.trim().toLowerCase()) {
      case 'oidc':
        return '/auth/oidc/callback'
      case 'wechat':
        return '/auth/wechat/callback'
      default:
        return '/auth/callback'
    }
  }

  function isPendingOAuthSessionResponse(data: PendingOAuthCreateAccountResponse): boolean {
    return data.auth_result === 'pending_session'
  }

  function getPendingOAuthSendCodeSessionResponse(
    data: PendingOAuthSendVerifyCodeResponse,
  ): PendingOAuthSendVerifyCodeResponse | null {
    return data.auth_result === 'pending_session' ? data : null
  }

  function persistPendingOAuthSession(provider: string, redirect?: string): void {
    authStore.setPendingAuthSession({
      token: pendingAuthToken.value,
      token_field: pendingAuthTokenField.value,
      provider: provider.trim() || pendingProvider.value.trim(),
      redirect: redirect || pendingRedirect.value || undefined,
    })
  }

  // ==================== Send Code ====================

  async function sendCode(): Promise<void> {
    isSendingCode.value = true
    errorMessage.value = ''
    let requestSucceeded = false
    let captchaProofUsed = false

    try {
      if (
        !shouldBypassRegistrationEmailPolicy() &&
        !isRegistrationEmailSuffixAllowed(email.value, registrationEmailSuffixWhitelist.value)
      ) {
        errorMessage.value = buildEmailSuffixNotAllowedMessage()
        appStore.showError(errorMessage.value)
        return
      }

      const requestPayload = {
        email: email.value,
        [pendingAuthTokenField.value]: pendingAuthToken.value || undefined,
        // 优先使用重发时新获取的 token（因为初始 token 可能已被使用）
        turnstile_token:
          turnstileEnabled.value || aliyunCaptchaEnabled.value
            ? resendTurnstileToken.value || initialTurnstileToken.value || undefined
            : undefined,
        tencent_captcha_ticket: tencentCaptchaEnabled.value
          ? resendTurnstileToken.value || initialTurnstileToken.value || undefined
          : undefined,
        tencent_captcha_randstr: tencentCaptchaEnabled.value
          ? resendTencentCaptchaRandstr.value || initialTencentCaptchaRandstr.value || undefined
          : undefined,
      } as Parameters<typeof sendVerifyCode>[0]
      captchaProofUsed = Boolean(requestPayload.turnstile_token || requestPayload.tencent_captcha_ticket)
      const response = isPendingOAuthFlow()
        ? await sendPendingOAuthVerifyCode(requestPayload)
        : await sendVerifyCode(requestPayload)
      requestSucceeded = true

      const pendingSendCodeSession = isPendingOAuthFlow()
        ? getPendingOAuthSendCodeSessionResponse(response as PendingOAuthSendVerifyCodeResponse)
        : null
      if (pendingSendCodeSession) {
        sessionStorage.removeItem('register_data')
        persistPendingOAuthSession(
          pendingSendCodeSession.provider || pendingProvider.value,
          pendingSendCodeSession.redirect,
        )
        await router.push(
          resolvePendingOAuthCallbackRoute(pendingSendCodeSession.provider || pendingProvider.value),
        )
        return
      }

      codeSent.value = true
      startCountdown(response.countdown)

      showResendTurnstile.value = false
    } catch (error: unknown) {
      errorMessage.value = buildRegistrationErrorMessage(error, t('auth.sendCodeFailed'))

      appStore.showError(errorMessage.value)
    } finally {
      if (captchaProofUsed) {
        clearStoredCaptchaProof()
        initialTurnstileToken.value = ''
        initialTencentCaptchaRandstr.value = ''
        resendTurnstileToken.value = ''
        resendTencentCaptchaRandstr.value = ''
        turnstileRef.value?.reset()
        if (!requestSucceeded && turnstileEnabled.value) {
          showResendTurnstile.value = true
        }
      }
      isSendingCode.value = false
    }
  }

  function clearStoredCaptchaProof(): void {
    const registerDataStr = sessionStorage.getItem('register_data')
    if (!registerDataStr) return

    try {
      const registerData = JSON.parse(registerDataStr) as Record<string, unknown>
      delete registerData.turnstile_token
      delete registerData.tencent_captcha_ticket
      delete registerData.tencent_captcha_randstr
      sessionStorage.setItem('register_data', JSON.stringify(registerData))
    } catch {
      // Invalid registration state is handled by the existing onMounted parser.
    }
  }

  // ==================== Handlers ====================

  async function handleResendCode(): Promise<void> {
    // Turnstile stays staged; Tencent is acquired from this action.
    if (turnstileEnabled.value && !showResendTurnstile.value) {
      showResendTurnstile.value = true
      return
    }

    if (turnstileEnabled.value && !resendTurnstileToken.value) {
      errors.value.turnstile = t('auth.completeVerification')
      return
    }

    if (!(await acquireResendActionProof())) {
      return
    }

    await sendCode()
  }

  function validateForm(): boolean {
    errors.value.code = ''

    if (!verifyCode.value.trim()) {
      errors.value.code = t('auth.codeRequired')
      return false
    }

    if (!/^\d{6}$/.test(verifyCode.value.trim())) {
      errors.value.code = t('auth.invalidCode')
      return false
    }

    return true
  }

  async function handleVerify(): Promise<void> {
    errorMessage.value = ''

    if (!validateForm()) {
      return
    }

    if (
      !shouldBypassRegistrationEmailPolicy() &&
      !isRegistrationEmailSuffixAllowed(email.value, registrationEmailSuffixWhitelist.value)
    ) {
      errorMessage.value = buildEmailSuffixNotAllowedMessage()
      appStore.showError(errorMessage.value)
      return
    }

    if (!(await acquireCreateAccountActionProof())) {
      return
    }

    isLoading.value = true

    try {
      if (isPendingOAuthFlow()) {
        const payload: Record<string, unknown> = {
          email: email.value,
          password: password.value,
          verify_code: verifyCode.value.trim(),
          ...((turnstileEnabled.value || aliyunCaptchaEnabled.value) && createAccountTurnstileToken.value
            ? { turnstile_token: createAccountTurnstileToken.value }
            : {}),
          ...(tencentCaptchaEnabled.value && createAccountTurnstileToken.value
            ? {
                tencent_captcha_ticket: createAccountTurnstileToken.value,
                tencent_captcha_randstr: createAccountTencentCaptchaRandstr.value,
              }
            : {}),
          ...oauthAffiliatePayload(affCode.value || loadAffiliateReferralCode()),
        }
        if (invitationCode.value) {
          payload.invitation_code = invitationCode.value
        }
        if (pendingAdoptionDecision.value?.adoptDisplayName !== undefined) {
          payload.adopt_display_name = pendingAdoptionDecision.value.adoptDisplayName
        }
        if (pendingAdoptionDecision.value?.adoptAvatar !== undefined) {
          payload.adopt_avatar = pendingAdoptionDecision.value.adoptAvatar
        }

        const { data } = await apiClient.post<PendingOAuthCreateAccountResponse>(
          '/auth/oauth/pending/create-account',
          payload,
        )
        if (isPendingOAuthSessionResponse(data)) {
          sessionStorage.removeItem('register_data')
          persistPendingOAuthSession(data.provider || pendingProvider.value, data.redirect)
          await router.push(resolvePendingOAuthCallbackRoute(data.provider || pendingProvider.value))
          return
        }
        if (!isOAuthLoginCompletion(data)) {
          throw new Error(t('auth.verifyFailed'))
        }

        persistOAuthTokenContext(data)
        await authStore.setToken(data.access_token)
        authStore.clearPendingAuthSession?.()
      } else {
        // Register with verification code
        await authStore.register({
          email: email.value,
          password: password.value,
          verify_code: verifyCode.value.trim(),
          turnstile_token:
            turnstileEnabled.value || aliyunCaptchaEnabled.value
              ? initialTurnstileToken.value || undefined
              : undefined,
          tencent_captcha_ticket: tencentCaptchaEnabled.value
            ? initialTurnstileToken.value || undefined
            : undefined,
          tencent_captcha_randstr: tencentCaptchaEnabled.value
            ? initialTencentCaptchaRandstr.value || undefined
            : undefined,
          promo_code: promoCode.value || undefined,
          invitation_code: invitationCode.value || undefined,
          ...(affCode.value ? { aff_code: affCode.value } : {}),
        })
      }

      // Clear session data
      sessionStorage.removeItem('register_data')
      clearAllAffiliateReferralCodes()

      // Show success toast
      appStore.showSuccess(t('auth.accountCreatedSuccess', { siteName: siteName.value }))

      // Redirect to dashboard
      await router.push(pendingRedirect.value || '/dashboard')
    } catch (error: unknown) {
      errorMessage.value = buildRegistrationErrorMessage(error, t('auth.verifyFailed'))

      appStore.showError(errorMessage.value)
    } finally {
      initialTurnstileToken.value = ''
      initialTencentCaptchaRandstr.value = ''
      if (pendingOAuthCreateCaptchaEnabled.value) {
        resetCreateAccountTurnstile()
      }
      isLoading.value = false
    }
  }

  function handleBack(): void {
    // Clear session data
    sessionStorage.removeItem('register_data')

    // Go back to registration
    router.push('/register')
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
    handleBack,
    t,
    email,
    hasRegisterData,
    handleVerify,
    isLoading,
    errors,
    verifyCode,
    codeSent,
    turnstileSiteKey,
    turnstileEnabled,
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
    actionCaptchaEnabled,
    showResendTurnstile,
    onCreateAccountTurnstileVerify,
    onCreateAccountTurnstileExpire,
    onCreateAccountTurnstileError,
    pendingOAuthCreateCaptchaEnabled,
    pendingOAuthCreateTurnstileRequired,
    createAccountTurnstileToken,
    countdown,
    handleResendCode,
    isSendingCode,
    resendTurnstileToken,
    captchaEnabled,
  })
  return () => (
    <AuthLayout
      {...ui.props({
        'data-s-bd0003614': '',
        slots: {
          footer: () => (
            <LiquidButton
              {...ui.props({
                'data-s-bd0003614': '',
                variant: 'ghost',
                onClick: $.handleBack,
                className: 'views-auth-email-verify-view__action-4',
              })}
            >
              {<Icon {...ui.props({ 'data-s-bd0003614': '', name: 'arrowLeft', size: 'sm' })} />}{' '}
              {ui.text($.t('auth.backToRegistration'))}
            </LiquidButton>
          ),
        },
      })}
    >
      {
        <div data-s-bd0003614="" className="views-auth-email-verify-view__panel">
          {
            <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-2">
              {
                <h2 data-s-bd0003614="" className="views-auth-email-verify-view__heading">
                  {ui.text($.t('auth.verifyYourEmail'))}
                </h2>
              }
              {
                <p data-s-bd0003614="" className="views-auth-email-verify-view__description">
                  {ui.text($.t('auth.sendCodeDesc'))}{' '}
                  {
                    <span data-s-bd0003614="" className="views-auth-email-verify-view__text">
                      {ui.text($.email)}
                    </span>
                  }
                </p>
              }
            </div>
          }
          {!$.hasRegisterData ? (
            <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-3">
              {
                <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-4">
                  {
                    <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-5">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-bd0003614': '',
                            name: 'exclamationCircle',
                            size: 'md',
                            className: 'views-auth-email-verify-view__icon',
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-6">
                      {
                        <p data-s-bd0003614="" className="views-auth-email-verify-view__description-2">
                          {ui.text($.t('auth.sessionExpired'))}
                        </p>
                      }
                      {
                        <p data-s-bd0003614="" className="views-auth-email-verify-view__description-3">
                          {ui.text($.t('auth.sessionExpiredDesc'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          ) : (
            <form
              {...ui.dom({
                'data-s-bd0003614': '',
                onSubmit: ui.event(['prevent'], $.handleVerify),
                className: 'views-auth-email-verify-view__form',
              })}
            >
              {
                <div data-s-bd0003614="">
                  {
                    <label
                      data-s-bd0003614=""
                      htmlFor="code"
                      className="views-auth-email-verify-view__panel-2 input-label"
                    >
                      {ui.text($.t('auth.verificationCode'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-bd0003614': '',
                          id: 'code',
                          type: 'text',
                          required: true,
                          autoComplete: 'one-time-code',
                          inputMode: 'numeric',
                          maxLength: '6',
                          disabled: $.isLoading,
                          className: [
                            'views-auth-email-verify-view__field input',
                            {
                              'input-error': $.errors.code,
                            },
                          ],
                          placeholder: '000000',
                        },
                        ui.control(
                          'input',
                          'text',
                          $.verifyCode,
                          ($next: any) => {
                            $.verifyCode = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p data-s-bd0003614="" className="views-auth-email-verify-view__panel-2 input-hint">
                      {ui.text($.t('auth.verificationCodeHint'))}
                    </p>
                  }
                </div>
              }
              {$.codeSent ? (
                <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-7">
                  {
                    <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-4">
                      {
                        <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-5">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-bd0003614': '',
                                name: 'checkCircle',
                                size: 'md',
                                className: 'views-auth-email-verify-view__icon-2',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <p data-s-bd0003614="" className="views-auth-email-verify-view__description-4">
                          {ui.text($.t('auth.codeSentSuccess'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.actionCaptchaEnabled || ($.turnstileEnabled && $.showResendTurnstile) ? (
                <div data-s-bd0003614="">
                  {
                    <TurnstileWidget
                      {...ui.props({
                        'data-s-bd0003614': '',
                        ref: ctx.attach('turnstileRef', turnstileRef),
                        siteKey: $.turnstileSiteKey,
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
              {$.pendingOAuthCreateCaptchaEnabled ? (
                <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-8">
                  {
                    <TurnstileWidget
                      {...ui.props({
                        'data-s-bd0003614': '',
                        ref: ctx.attach('createAccountTurnstileRef', createAccountTurnstileRef),
                        siteKey: $.turnstileSiteKey,
                        turnstileEnabled: $.turnstileEnabled,
                        turnstileSiteKey: $.turnstileSiteKey,
                        tencentEnabled: $.tencentCaptchaEnabled,
                        tencentAppId: $.tencentCaptchaAppId,
                        tencentRegion: $.tencentCaptchaRegion,
                        aliyunEnabled: $.aliyunCaptchaEnabled,
                        aliyunSceneId: $.aliyunCaptchaSceneId,
                        aliyunPrefix: $.aliyunCaptchaPrefix,
                        aliyunRegion: $.aliyunCaptchaRegion,
                        onVerify: $.onCreateAccountTurnstileVerify,
                        onExpire: $.onCreateAccountTurnstileExpire,
                        onError: $.onCreateAccountTurnstileError,
                      })}
                    />
                  }
                </div>
              ) : null}
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-bd0003614': '',
                    'aria-busy': $.isLoading,
                    type: 'submit',
                    disabled:
                      $.isLoading ||
                      !$.verifyCode ||
                      ($.pendingOAuthCreateTurnstileRequired && !$.createAccountTurnstileToken),
                    className: 'views-auth-email-verify-view__action',
                  })}
                >
                  {
                    <LoadingButtonContent
                      {...ui.props({
                        'data-s-bd0003614': '',
                        loading: $.isLoading,
                        loadingText: $.t('auth.verifying'),
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-bd0003614': '',
                            name: 'checkCircle',
                            size: 'md',
                            className: 'views-auth-email-verify-view__icon-4',
                          })}
                        />
                      }{' '}
                      {ui.text($.t('auth.verifyAndCreate'))}
                    </LoadingButtonContent>
                  }
                </LiquidButton>
              }
              {
                <div data-s-bd0003614="" className="views-auth-email-verify-view__panel-2">
                  {$.countdown > 0 ? (
                    <button
                      {...ui.dom({
                        'data-s-bd0003614': '',
                        type: 'button',
                        disabled: true,
                        className: 'views-auth-email-verify-view__action-2',
                      })}
                    >
                      {ui.text(
                        $.t('auth.resendCountdown', {
                          countdown: $.countdown,
                        }),
                      )}
                    </button>
                  ) : (
                    <LiquidButton
                      {...ui.props({
                        'data-s-bd0003614': '',
                        variant: 'ghost',
                        type: 'button',
                        onClick: $.handleResendCode,
                        disabled:
                          $.isSendingCode ||
                          ($.turnstileEnabled && $.showResendTurnstile && !$.resendTurnstileToken),
                        className: 'views-auth-email-verify-view__action-3',
                      })}
                    >
                      {$.isSendingCode ? (
                        <span data-s-bd0003614="">{ui.text($.t('auth.sendingCode'))}</span>
                      ) : $.captchaEnabled && !$.showResendTurnstile ? (
                        <span data-s-bd0003614="">{ui.text($.t('auth.clickToResend'))}</span>
                      ) : (
                        <span data-s-bd0003614="">{ui.text($.t('auth.resendCode'))}</span>
                      )}
                    </LiquidButton>
                  )}
                </div>
              }
            </form>
          )}
        </div>
      }
    </AuthLayout>
  )
})
