import { shallowRef as handleRef } from '@/ui/state'
import { AuthField, AuthSubmit } from '@/components/auth/AuthForm'
import { computed, ref, reactive, onMounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import Icon from '@/components/icons/Icon'
import TurnstileWidget from '@/components/CaptchaChallenge'
import { useAppStore } from '@/stores'
import { forgotPassword } from '@/api/auth'
import { RouterLink } from '@/router/navigation'

import * as ui from '@/ui/view'

export default ui.view('ForgotPasswordView', [], [], [], (ctx) => {
  const { t } = useI18n()

  // ==================== Stores ====================

  const appStore = useAppStore()

  // ==================== State ====================

  const isLoading = ref<boolean>(false)
  const isSubmitted = ref<boolean>(false)
  const errorMessage = ref<string>('')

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

  // Turnstile
  const turnstileRef = handleRef<React.ComponentRef<typeof TurnstileWidget> | null>(null)
  const turnstileToken = ref<string>('')
  const tencentCaptchaRandstr = ref<string>('')
  const aliyunCaptchaReady = computed(
    () =>
      aliyunCaptchaEnabled.value && Boolean(aliyunCaptchaSceneId.value) && Boolean(aliyunCaptchaPrefix.value),
  )
  // 动作触发式验证码（腾讯/阿里云）：提交时弹窗验证
  const actionCaptchaEnabled = computed(
    () => (tencentCaptchaEnabled.value && Boolean(tencentCaptchaAppId.value)) || aliyunCaptchaReady.value,
  )
  const captchaEnabled = computed(
    () => (turnstileEnabled.value && Boolean(turnstileSiteKey.value)) || actionCaptchaEnabled.value,
  )

  const formData = reactive({
    email: '',
  })

  const errors = reactive({
    email: '',
    turnstile: '',
  })

  const validationToastMessage = computed(() => errors.email || errors.turnstile || '')

  watch(validationToastMessage, (value, previousValue) => {
    if (value && value !== previousValue) {
      appStore.showError(value)
    }
  })

  // ==================== Lifecycle ====================

  onMounted(async () => {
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
    } catch (error) {
      console.error('Failed to load public settings:', error)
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
    errors.email = ''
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

    // Turnstile validation
    if (turnstileEnabled.value && !turnstileToken.value) {
      errors.turnstile = t('auth.completeVerification')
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

    if (!(await acquireActionProof())) {
      return
    }

    isLoading.value = true

    try {
      await forgotPassword({
        email: formData.email,
        turnstile_token:
          turnstileEnabled.value || aliyunCaptchaEnabled.value ? turnstileToken.value : undefined,
        tencent_captcha_ticket: tencentCaptchaEnabled.value ? turnstileToken.value : undefined,
        tencent_captcha_randstr: tencentCaptchaEnabled.value ? tencentCaptchaRandstr.value : undefined,
      })

      isSubmitted.value = true
      appStore.showSuccess(t('auth.resetEmailSent'))
    } catch (error: unknown) {
      const err = error as { message?: string; response?: { data?: { detail?: string } } }

      if (err.response?.data?.detail) {
        errorMessage.value = err.response.data.detail
      } else if (err.message) {
        errorMessage.value = err.message
      } else {
        errorMessage.value = t('auth.sendResetLinkFailed')
      }

      appStore.showError(errorMessage.value)
    } finally {
      if (captchaEnabled.value) {
        resetCaptchaProof()
      }
      isLoading.value = false
    }
  }

  const $ = ui.bindings({
    t,
    isSubmitted,
    handleSubmit,
    isLoading,
    errors,
    formData,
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
    turnstileToken,
  })

  return () => (
    <AuthLayout
      slots={{
        footer: $.isSubmitted ? undefined : () => (
          <p>
            {$.t('auth.rememberedPassword')}{' '}
            <RouterLink className="auth-link" to="/login">{$.t('auth.signIn')}</RouterLink>
          </p>
        ),
      }}
    >
      <div className="grid gap-2 text-center">
        <h2 className="text-xl font-semibold text-foreground">{$.t('auth.forgotPasswordTitle')}</h2>
        {!$.isSubmitted && (
          <p className="text-sm leading-relaxed text-muted-foreground">{$.t('auth.forgotPasswordHint')}</p>
        )}
      </div>

      {$.isSubmitted ? (
        <div className="grid justify-items-center gap-3 text-center" role="status">
          <Icon name="checkCircle" size="lg" className="text-success" />
          <h3 className="font-semibold">{$.t('auth.resetEmailSent')}</h3>
          <p className="text-sm text-muted-foreground">{$.t('auth.resetEmailSentHint')}</p>
          <RouterLink className="auth-link inline-flex items-center gap-2" to="/login">
            <Icon name="arrowLeft" size="sm" />
            {$.t('auth.backToLogin')}
          </RouterLink>
        </div>
      ) : (
        <form className="auth-form" onSubmit={ui.event(['prevent'], $.handleSubmit)}>
          <AuthField
            id="email"
            icon="mail"
            label={$.t('auth.emailLabel')}
            type="email"
            autoFocus
            autoComplete="email"
            required
            disabled={$.isLoading}
            aria-invalid={Boolean($.errors.email)}
            placeholder={$.t('auth.emailPlaceholder')}
            value={$.formData.email}
            onChange={(event) => { $.formData.email = event.currentTarget.value }}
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
            icon="mail"
            loading={$.isLoading}
            loadingText={$.t('auth.sendingResetLink')}
            disabled={$.isLoading || ($.turnstileEnabled && !$.turnstileToken)}
          >
            {$.t('auth.sendResetLink')}
          </AuthSubmit>
        </form>
      )}
    </AuthLayout>
  )
})
