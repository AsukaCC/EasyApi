import { LiquidButton, LiquidInput, buttonVariants } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, computed, onMounted, watch } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { AuthLayout } from '@/components/layout'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores'
import { resetPassword } from '@/api/auth'
import { RouterLink } from '@/router/navigation'
import './ResetPasswordView.css'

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
  const showPassword = ref<boolean>(false)
  const showConfirmPassword = ref<boolean>(false)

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
    if (!formData.password) {
      errors.password = t('auth.passwordRequired')
      isValid = false
    } else if (formData.password.length < 6) {
      errors.password = t('auth.passwordMinLength')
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
    showPassword,
    isLoading,
    errors,
    formData,
    showConfirmPassword,
  })
  return () => (
    <AuthLayout
      {...ui.props({
        'data-s-d569a85de': '',
        slots: {
          footer: () => (
            <p data-s-d569a85de="" className="views-auth-reset-password-view__description-4">
              {ui.text($.t('auth.rememberedPassword'))}{' '}
              {
                <RouterLink
                  {...ui.props({
                    'data-s-d569a85de': '',
                    to: '/login',
                    className: 'views-auth-reset-password-view__router-link-3',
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
        <div data-s-d569a85de="" className="views-auth-reset-password-view__panel">
          {
            <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-2">
              {
                <h2 data-s-d569a85de="" className="views-auth-reset-password-view__heading">
                  {ui.text($.t('auth.resetPasswordTitle'))}
                </h2>
              }
              {
                <p data-s-d569a85de="" className="views-auth-reset-password-view__description">
                  {ui.text($.t('auth.resetPasswordHint'))}
                </p>
              }
            </div>
          }
          {$.isInvalidLink ? (
            <div data-s-d569a85de="" className="views-auth-reset-password-view__panel">
              {
                <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-3 card-body">
                  {
                    <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-4">
                      {
                        <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-5">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-d569a85de': '',
                                name: 'exclamationCircle',
                                size: 'lg',
                                className: 'views-auth-reset-password-view__icon',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-d569a85de="">
                          {
                            <h3 data-s-d569a85de="" className="views-auth-reset-password-view__heading-2">
                              {ui.text($.t('auth.invalidResetLink'))}
                            </h3>
                          }
                          {
                            <p data-s-d569a85de="" className="views-auth-reset-password-view__description-2">
                              {ui.text($.t('auth.invalidResetLinkHint'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-2">
                  {
                    <RouterLink
                      {...ui.props({
                        'data-s-d569a85de': '',
                        to: '/forgot-password',
                        className: 'views-auth-reset-password-view__router-link',
                      })}
                    >
                      {ui.text($.t('auth.requestNewResetLink'))}
                    </RouterLink>
                  }
                </div>
              }
            </div>
          ) : $.isSuccess ? (
            <div data-s-d569a85de="" className="views-auth-reset-password-view__panel">
              {
                <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-6 card-body">
                  {
                    <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-4">
                      {
                        <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-d569a85de': '',
                                name: 'checkCircle',
                                size: 'lg',
                                className: 'views-auth-reset-password-view__icon-2',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-d569a85de="">
                          {
                            <h3 data-s-d569a85de="" className="views-auth-reset-password-view__heading-3">
                              {ui.text($.t('auth.passwordResetSuccess'))}
                            </h3>
                          }
                          {
                            <p data-s-d569a85de="" className="views-auth-reset-password-view__description-3">
                              {ui.text($.t('auth.passwordResetSuccessHint'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-2">
                  {
                    <RouterLink
                      {...ui.props({
                        'data-s-d569a85de': '',
                        to: '/login',
                        className: buttonVariants({ variant: 'default', className: 'views-auth-reset-password-view__router-link-2' }),
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-d569a85de': '', name: 'login', size: 'md' })} />}{' '}
                      {ui.text($.t('auth.signIn'))}
                    </RouterLink>
                  }
                </div>
              }
            </div>
          ) : (
            <form
              {...ui.dom({
                'data-s-d569a85de': '',
                onSubmit: ui.event(['prevent'], $.handleSubmit),
                className: 'views-auth-reset-password-view__form',
              })}
            >
              {
                <div data-s-d569a85de="">
                  {
                    <label data-s-d569a85de="" htmlFor="email" className="input-label">
                      {ui.text($.t('auth.emailLabel'))}
                    </label>
                  }
                  {
                    <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-8">
                      {
                        <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-9">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-d569a85de': '',
                                name: 'mail',
                                size: 'md',
                                className: 'views-auth-reset-password-view__icon-3',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <LiquidInput
                          {...ui.dom({
                            'data-s-d569a85de': '',
                            id: 'email',
                            value: $.email,
                            type: 'email',
                            readOnly: true,
                            disabled: true,
                            className: 'views-auth-reset-password-view__field input',
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-d569a85de="">
                  {
                    <label data-s-d569a85de="" htmlFor="password" className="input-label">
                      {ui.text($.t('auth.newPassword'))}
                    </label>
                  }
                  {
                    <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-8">
                      {
                        <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-9">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-d569a85de': '',
                                name: 'lock',
                                size: 'md',
                                className: 'views-auth-reset-password-view__icon-3',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <LiquidInput passwordToggle={false}
                          {...ui.dom(
                            {
                              'data-s-d569a85de': '',
                              id: 'password',
                              type: $.showPassword ? 'text' : 'password',
                              required: true,
                              autoComplete: 'new-password',
                              disabled: $.isLoading,
                              className: [
                                'views-auth-reset-password-view__field-2 input',
                                {
                                  'input-error': $.errors.password,
                                },
                              ],
                              placeholder: $.t('auth.newPasswordPlaceholder'),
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
                            'data-s-d569a85de': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.showPassword = !$.showPassword
                            },
                            className: 'views-auth-reset-password-view__action',
                          })}
                        >
                          {$.showPassword ? (
                            <Icon {...ui.props({ 'data-s-d569a85de': '', name: 'eyeOff', size: 'md' })} />
                          ) : (
                            <Icon {...ui.props({ 'data-s-d569a85de': '', name: 'eye', size: 'md' })} />
                          )}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-d569a85de="">
                  {
                    <label data-s-d569a85de="" htmlFor="confirmPassword" className="input-label">
                      {ui.text($.t('auth.confirmPassword'))}
                    </label>
                  }
                  {
                    <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-8">
                      {
                        <div data-s-d569a85de="" className="views-auth-reset-password-view__panel-9">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-d569a85de': '',
                                name: 'lock',
                                size: 'md',
                                className: 'views-auth-reset-password-view__icon-3',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <LiquidInput passwordToggle={false}
                          {...ui.dom(
                            {
                              'data-s-d569a85de': '',
                              id: 'confirmPassword',
                              type: $.showConfirmPassword ? 'text' : 'password',
                              required: true,
                              autoComplete: 'new-password',
                              disabled: $.isLoading,
                              className: [
                                'views-auth-reset-password-view__field-2 input',
                                {
                                  'input-error': $.errors.confirmPassword,
                                },
                              ],
                              placeholder: $.t('auth.confirmPasswordPlaceholder'),
                            },
                            ui.control(
                              'input',
                              $.showConfirmPassword ? 'text' : 'password',
                              $.formData.confirmPassword,
                              ($next: any) => {
                                $.formData.confirmPassword = $next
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
                            'data-s-d569a85de': '',
                            variant: 'ghost',
                            type: 'button',
                            onClick: () => {
                              $.showConfirmPassword = !$.showConfirmPassword
                            },
                            className: 'views-auth-reset-password-view__action',
                          })}
                        >
                          {$.showConfirmPassword ? (
                            <Icon {...ui.props({ 'data-s-d569a85de': '', name: 'eyeOff', size: 'md' })} />
                          ) : (
                            <Icon {...ui.props({ 'data-s-d569a85de': '', name: 'eye', size: 'md' })} />
                          )}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-d569a85de': '',
                    'aria-busy': $.isLoading,
                    type: 'submit',
                    disabled: $.isLoading,
                    className: 'views-auth-reset-password-view__action-2',
                  })}
                >
                  {
                    <LoadingButtonContent
                      {...ui.props({
                        'data-s-d569a85de': '',
                        loading: $.isLoading,
                        loadingText: $.t('auth.resettingPassword'),
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-d569a85de': '',
                            name: 'checkCircle',
                            size: 'md',
                            className: 'views-auth-reset-password-view__icon-5',
                          })}
                        />
                      }{' '}
                      {ui.text($.t('auth.resetPassword'))}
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
