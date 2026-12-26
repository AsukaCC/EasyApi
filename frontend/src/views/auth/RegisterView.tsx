import PasswordStrength from '@/components/auth/PasswordStrength'
import { passwordIssue } from '@/utils/passwordPolicy'
import { shallowRef as handleRef } from '@/ui/state'
import { AuthDivider, AuthField, AuthSubmit } from '@/components/auth/AuthForm'
import { siteDisplayName } from '@/utils/siteName'
import { computed, ref, reactive, onMounted, onUnmounted, watch } from '@/ui/state'
import { RouterLink, useRouter, useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import EmailOAuthButtons from '@/components/auth/EmailOAuthButtons'
import Icon from '@/components/icons/Icon'
import TurnstileWidget from '@/components/CaptchaChallenge'
import { useAuthStore, useAppStore } from '@/stores'
import {
  buildOAuthLoginStartURL,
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

import * as ui from '@/ui/view'

export default ui.view('RegisterView', [], [], [], (ctx) => {
  const { t, locale } = useI18n()

  // ==================== Router & Stores ====================

  const router = useRouter()
  const route = useRoute()
  const authStore = useAuthStore()
  const appStore = useAppStore()

  // ==================== State ====================

  const isLoading = ref<boolean>(false)
  const settingsLoaded = ref<boolean>(false)
  const errorMessage = ref<string>('')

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
  const githubOAuthEnabled = ref<boolean>(false)
  const googleOAuthEnabled = ref<boolean>(false)
  const registrationEmailSuffixWhitelist = ref<string[]>([])
  // 域名限量注册开关：开启时非白名单域名可注册 1 个账户（由后端判定），前端不做白名单预检。
  const emailDomainQuotaEnabled = ref<boolean>(false)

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

  // Keep the confirmation out of registration payloads and the email-verification handoff.
  const confirmPassword = ref('')
  const confirmationTouched = ref(false)
  const confirmationError = computed(() => {
    if (!confirmationTouched.value) return ''
    if (!confirmPassword.value) return t('auth.confirmPasswordRequired')
    return formData.password === confirmPassword.value ? '' : t('auth.passwordsDoNotMatch')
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
      githubOAuthEnabled.value ||
      googleOAuthEnabled.value,
  )


  const registrationActionDisabled = computed(
    () => isLoading.value || !settingsLoaded.value,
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
      githubOAuthEnabled.value = settings.github_oauth_enabled
      googleOAuthEnabled.value = settings.google_oauth_enabled
      registrationEmailSuffixWhitelist.value = normalizeRegistrationEmailSuffixWhitelist(
        settings.registration_email_suffix_whitelist || [],
      )
      emailDomainQuotaEnabled.value = settings.registration_email_domain_quota_enabled === true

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
    const issue = formData.password ? passwordIssue(formData.password) : 'auth.passwordRequired'
    if (issue) {
      errors.password = t(issue)
      isValid = false
    }

    confirmationTouched.value = true
    if (confirmationError.value) isValid = false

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
    if (registrationActionDisabled.value || !registrationEnabled.value) return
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

    isLoading.value = true

    try {
      if (!(await acquireActionProof())) return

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
      appStore.showSuccess(t('auth.accountCreatedSuccess', { siteName: siteDisplayName(appStore.siteName) }))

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
    registrationEnabled,
    settingsLoaded,
    handleRegister,
    registrationActionDisabled,
    confirmPassword,
    confirmationTouched,
    confirmationError,
    errors,
    formData,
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
    isLoading,
    turnstileToken,
    emailVerifyEnabled,
    githubOAuthEnabled,
    googleOAuthEnabled,
    handleOAuthStart,
    showOAuthLogin,
  })

  return () => (
    <AuthLayout
      slots={{
        footer: () => (
          <p>
            {$.t('auth.alreadyHaveAccount')}{' '}
            <RouterLink className="auth-link" to="/login">{$.t('auth.signIn')}</RouterLink>
          </p>
        ),
      }}
    >
      <h2 className="text-center text-xl font-semibold text-foreground">{$.t('auth.createAccount')}</h2>
      {!$.registrationEnabled && $.settingsLoaded ? (
        <p className="flex items-center justify-center gap-2 text-sm text-muted-foreground" role="status">
          <Icon name="exclamationCircle" size="sm" />
          {$.t('auth.registrationDisabled')}
        </p>
      ) : (
        <form className="auth-form" onSubmit={ui.event(['prevent'], $.handleRegister)}>
          <AuthField
            id="email"
            icon="mail"
            label={$.t('auth.emailLabel')}
            type="email"
            autoFocus
            autoComplete="email"
            required
            disabled={$.registrationActionDisabled}
            aria-invalid={Boolean($.errors.email)}
            placeholder={$.t('auth.emailPlaceholder')}
            value={$.formData.email}
            onChange={(event) => { $.formData.email = event.currentTarget.value }}
          />
          <div className="grid gap-1.5">
            <AuthField
              id="password"
              icon="lock"
              label={$.t('auth.passwordLabel')}
              type="password"
              autoComplete="new-password"
              required
              disabled={$.registrationActionDisabled}
              aria-invalid={Boolean($.formData.password && passwordIssue($.formData.password))}
              aria-describedby="password-hint"
              placeholder={$.t('auth.createPasswordPlaceholder')}
              value={$.formData.password}
              onChange={(event) => { $.formData.password = event.currentTarget.value }}
            />
            <PasswordStrength id="password-hint" value={$.formData.password} />
          </div>
          <div className="grid gap-1.5">
            <AuthField
              id="confirmPassword"
              icon="lock"
              label={$.t('auth.confirmPassword')}
              type="password"
              autoComplete="new-password"
              required
              disabled={$.registrationActionDisabled}
              aria-invalid={Boolean($.confirmationError)}
              aria-describedby={$.confirmationError ? 'confirm-password-error' : undefined}
              placeholder={$.t('auth.confirmPasswordPlaceholder')}
              value={$.confirmPassword}
              onChange={event => { $.confirmPassword = event.currentTarget.value }}
              onBlur={() => { $.confirmationTouched = true }}
              onInvalid={() => { $.confirmationTouched = true }}
            />
            {$.confirmationError && (
              <p id="confirm-password-error" className="text-xs text-destructive" role="alert">
                {$.confirmationError}
              </p>
            )}
          </div>
          {($.affiliateEnabled || $.invitationCodeRequired) && (
            <div
              className="grid gap-1.5"
              data-testid={$.invitationCodeRequired ? 'invitation-code-field' : 'affiliate-invitation-field'}
            >
              <AuthField
                id={$.invitationCodeRequired ? 'invitation_code' : 'affiliate_code'}
                icon="key"
                label={
                  <>
                    {$.t('auth.invitationCodeLabel')}
                    {!$.invitationCodeRequired && <span className="text-muted-foreground">({$.t('common.optional')})</span>}
                  </>
                }
                type="text"
                required={$.invitationCodeRequired}
                disabled={$.registrationActionDisabled}
                aria-invalid={Boolean($.errors.affCode)}
                aria-describedby={$.errors.affCode ? 'invitation-error' : undefined}
                placeholder={$.t('auth.invitationCodePlaceholder')}
                value={$.formData.aff_code}
                onChange={(event) => { $.formData.aff_code = event.currentTarget.value }}
              />
              {$.errors.affCode && <p className="text-xs text-destructive" id="invitation-error">{$.errors.affCode}</p>}
            </div>
          )}
          {$.promoCodeEnabled && (
            <div className="grid gap-1.5">
              <AuthField
                id="promo_code"
                icon="gift"
                label={<>{$.t('auth.promoCodeLabel')} <span className="text-muted-foreground">({$.t('common.optional')})</span></>}
                type="text"
                disabled={$.registrationActionDisabled}
                aria-invalid={$.promoValidation.invalid}
                placeholder={$.t('auth.promoCodePlaceholder')}
                value={$.formData.promo_code}
                onChange={(event) => {
                  $.formData.promo_code = event.currentTarget.value
                  $.handlePromoCodeInput()
                }}
                loading={$.promoValidating}
                endAddon={!$.promoValidating && ($.promoValidation.valid ? (
                  <Icon name="checkCircle" size="sm" className="text-success" />
                ) : $.promoValidation.invalid ? (
                  <Icon name="exclamationCircle" size="sm" className="text-destructive" />
                ) : null)}
              />
              {$.promoValidation.valid && (
                <p className="flex items-center gap-1 text-xs text-success" role="status">
                  <Icon name="gift" size="sm" />
                  {$.t('auth.promoCodeValid', { amount: $.formatPoints($.promoValidation.bonusAmount) })}
                </p>
              )}
            </div>
          )}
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
            icon="userPlus"
            loading={$.isLoading}
            loadingText={$.t('auth.processing')}
            disabled={$.registrationActionDisabled || Boolean(passwordIssue($.formData.password)) ||
                ($.turnstileEnabled && !$.turnstileToken)}
          >
            {$.emailVerifyEnabled ? $.t('auth.continue') : $.t('auth.createAccount')}
          </AuthSubmit>
        </form>
      )}
      {$.showOAuthLogin && (
        <div className="grid min-w-0 grid-cols-1 gap-3">
          <AuthDivider>{$.t('auth.oauthOrContinue')}</AuthDivider>
          <EmailOAuthButtons
            disabled={$.registrationActionDisabled}
            affCode={$.formData.aff_code}
            promoCode={$.formData.promo_code}
            githubEnabled={$.githubOAuthEnabled}
            googleEnabled={$.googleOAuthEnabled}
            showDivider={false}
            onStart={$.handleOAuthStart}
          />
        </div>
      )}
    </AuthLayout>
  )
})
