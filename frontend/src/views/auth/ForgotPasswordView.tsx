import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { computed, ref, reactive, onMounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import Icon from '@/components/icons/Icon'
import TurnstileWidget from '@/components/CaptchaChallenge'
import { useAppStore } from '@/stores'
import { forgotPassword } from '@/api/auth'
import { RouterLink } from '@/router/navigation'
import './ForgotPasswordView.css'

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
      {...ui.props({
        'data-s-cad6b059c': '',
        slots: {
          footer: () => (
            <p data-s-cad6b059c="" className="views-auth-forgot-password-view__description-3">
              {ui.text($.t('auth.rememberedPassword'))}{' '}
              {
                <RouterLink
                  {...ui.props({
                    'data-s-cad6b059c': '',
                    to: '/login',
                    className: 'views-auth-forgot-password-view__router-link-2',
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
        <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel">
          {
            <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel-2">
              {
                <h2 data-s-cad6b059c="" className="views-auth-forgot-password-view__heading">
                  {ui.text($.t('auth.forgotPasswordTitle'))}
                </h2>
              }
              {
                <p data-s-cad6b059c="" className="views-auth-forgot-password-view__description">
                  {ui.text($.t('auth.forgotPasswordHint'))}
                </p>
              }
            </div>
          }
          {$.isSubmitted ? (
            <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel">
              {
                <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel-3 card-body">
                  {
                    <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel-4">
                      {
                        <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel-5">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-cad6b059c': '',
                                name: 'checkCircle',
                                size: 'lg',
                                className: 'views-auth-forgot-password-view__icon',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-cad6b059c="">
                          {
                            <h3 data-s-cad6b059c="" className="views-auth-forgot-password-view__heading-2">
                              {ui.text($.t('auth.resetEmailSent'))}
                            </h3>
                          }
                          {
                            <p data-s-cad6b059c="" className="views-auth-forgot-password-view__description-2">
                              {ui.text($.t('auth.resetEmailSentHint'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel-2">
                  {
                    <RouterLink
                      {...ui.props({
                        'data-s-cad6b059c': '',
                        to: '/login',
                        className: 'views-auth-forgot-password-view__router-link',
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-cad6b059c': '', name: 'arrowLeft', size: 'sm' })} />}{' '}
                      {ui.text($.t('auth.backToLogin'))}
                    </RouterLink>
                  }
                </div>
              }
            </div>
          ) : (
            <form
              {...ui.dom({
                'data-s-cad6b059c': '',
                onSubmit: ui.event(['prevent'], $.handleSubmit),
                className: 'views-auth-forgot-password-view__form',
              })}
            >
              {
                <div data-s-cad6b059c="">
                  {
                    <label data-s-cad6b059c="" htmlFor="email" className="input-label">
                      {ui.text($.t('auth.emailLabel'))}
                    </label>
                  }
                  {
                    <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel-6">
                      {
                        <div data-s-cad6b059c="" className="views-auth-forgot-password-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-cad6b059c': '',
                                name: 'mail',
                                size: 'md',
                                className: 'views-auth-forgot-password-view__icon-2',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-cad6b059c': '',
                              id: 'email',
                              type: 'email',
                              required: true,
                              autoFocus: true,
                              autoComplete: 'email',
                              disabled: $.isLoading,
                              className: [
                                'views-auth-forgot-password-view__field input',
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
              {$.captchaEnabled ? (
                <div data-s-cad6b059c="">
                  {
                    <TurnstileWidget
                      {...ui.props({
                        'data-s-cad6b059c': '',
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
                    'data-s-cad6b059c': '',
                    'aria-busy': $.isLoading,
                    type: 'submit',
                    disabled: $.isLoading || ($.turnstileEnabled && !$.turnstileToken),
                    className: 'views-auth-forgot-password-view__action',
                  })}
                >
                  {
                    <LoadingButtonContent
                      {...ui.props({
                        'data-s-cad6b059c': '',
                        loading: $.isLoading,
                        loadingText: $.t('auth.sendingResetLink'),
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-cad6b059c': '',
                            name: 'mail',
                            size: 'md',
                            className: 'views-auth-forgot-password-view__icon-4',
                          })}
                        />
                      }{' '}
                      {ui.text($.t('auth.sendResetLink'))}
                    </LoadingButtonContent>
                  }
                </LiquidButton>
              }
            </form>
          )}
        </div>
      }
    </AuthLayout>
  )
})
