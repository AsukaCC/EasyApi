import { LiquidButton } from '@/components/liquid'
import { ref, onMounted, onUnmounted, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { totpAPI } from '@/api'

import * as ui from '@/ui/view'

export default ui.view('TotpDisableDialog', [], ['onClose', 'onSuccess'], [], (ctx) => {
  const emit = ctx.events<{
    close: []
    success: []
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()

  const methodLoading = ref(true)
  const verificationMethod = ref<'email' | 'password'>('password')
  const loading = ref(false)
  const sendingCode = ref(false)
  let disposed = false
  const codeCooldown = ref(0)
  const cooldownTimer = ref<ReturnType<typeof setInterval> | null>(null)
  const form = ref({
    emailCode: '',
    password: '',
  })

  const canSubmit = computed(() => {
    if (verificationMethod.value === 'email') {
      return form.value.emailCode.length === 6
    }
    return form.value.password.length > 0
  })

  const loadVerificationMethod = async () => {
    methodLoading.value = true
    try {
      const method = await totpAPI.getVerificationMethod()
      verificationMethod.value = method.method
    } catch (err: any) {
      appStore.showError(err.response?.data?.message || t('common.error'))
      emit('close')
    } finally {
      methodLoading.value = false
    }
  }

  const handleSendCode = async () => {
    sendingCode.value = true
    try {
      await totpAPI.sendVerifyCode()
      if (disposed) return
      appStore.showSuccess(t('profile.totp.codeSent'))
      // Start cooldown
      codeCooldown.value = 60
      if (cooldownTimer.value) {
        clearInterval(cooldownTimer.value)
        cooldownTimer.value = null
      }
      cooldownTimer.value = setInterval(() => {
        codeCooldown.value--
        if (codeCooldown.value <= 0) {
          if (cooldownTimer.value) {
            clearInterval(cooldownTimer.value)
            cooldownTimer.value = null
          }
        }
      }, 1000)
    } catch (err: any) {
      appStore.showError(err.response?.data?.message || t('profile.totp.sendCodeFailed'))
    } finally {
      sendingCode.value = false
    }
  }

  const handleDisable = async () => {
    if (!canSubmit.value) return

    loading.value = true

    try {
      const request =
        verificationMethod.value === 'email'
          ? { email_code: form.value.emailCode }
          : { password: form.value.password }

      await totpAPI.disable(request)
      appStore.showSuccess(t('profile.totp.disableSuccess'))
      emit('success')
    } catch (err: any) {
      appStore.showError(err.response?.data?.message || t('profile.totp.disableFailed'))
    } finally {
      loading.value = false
    }
  }

  onMounted(() => {
    loadVerificationMethod()
  })

  onUnmounted(() => {
    disposed = true
    if (cooldownTimer.value) {
      clearInterval(cooldownTimer.value)
      cooldownTimer.value = null
    }
  })

  const $ = ui.bindings({
    t,
    methodLoading,
    handleDisable,
    form,
    sendingCode,
    codeCooldown,
    handleSendCode,
    verificationMethod,
    loading,
    canSubmit,
  })
  return () => (
    <div
      {...ui.dom({
        className: 'components-user-profile-totp-disable-dialog__panel',
        onClick: ui.event(['self'], () => {
          ctx.emit('close')
        }),
      })}
    >
      {
        <div className="components-user-profile-totp-disable-dialog__panel-2">
          {
            <div
              {...ui.dom({
                className: 'components-user-profile-totp-disable-dialog__panel-3',
                onClick: () => {
                  ctx.emit('close')
                },
              })}
            />
          }
          {
            <div className="components-user-profile-totp-disable-dialog__panel-4 card-body">
              {
                <div className="components-user-profile-totp-disable-dialog__panel-5">
                  {
                    <div className="components-user-profile-totp-disable-dialog__panel-6">
                      {
                        <svg
                          {...ui.dom({
                            className: 'components-user-profile-totp-disable-dialog__icon',
                            fill: 'none',
                            viewBox: '0 0 24 24',
                            stroke: 'currentColor',
                            strokeWidth: '1.5',
                          })}
                        >
                          {
                            <path
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              d="M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008H12v-.008z"
                            />
                          }
                        </svg>
                      }
                    </div>
                  }
                  {
                    <h3 className="components-user-profile-totp-disable-dialog__heading">
                      {ui.text($.t('profile.totp.disableTitle'))}
                    </h3>
                  }
                  {
                    <p className="components-user-profile-totp-disable-dialog__description">
                      {ui.text($.t('profile.totp.disableWarning'))}
                    </p>
                  }
                </div>
              }
              {$.methodLoading ? (
                <div className="components-user-profile-totp-disable-dialog__panel-7">
                  {<div className="components-user-profile-totp-disable-dialog__panel-8" />}
                </div>
              ) : (
                <form
                  {...ui.dom({
                    onSubmit: ui.event(['prevent'], $.handleDisable),
                    className: 'components-user-profile-totp-disable-dialog__form',
                  })}
                >
                  {$.verificationMethod === 'email' ? (
                    <div>
                      {<label className="input-label">{ui.text($.t('profile.totp.emailCode'))}</label>}
                      {
                        <div className="components-user-profile-totp-disable-dialog__panel-9">
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'text',
                                  maxLength: '6',
                                  inputMode: 'numeric',
                                  className: 'components-user-profile-totp-disable-dialog__field input',
                                  placeholder: $.t('profile.totp.enterEmailCode'),
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.form.emailCode,
                                  ($next: any) => {
                                    $.form.emailCode = $next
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
                                variant: 'outline',
                                type: 'button',
                                className:
                                  'components-user-profile-totp-disable-dialog__action btn btn-secondary',
                                disabled: $.sendingCode || $.codeCooldown > 0,
                                onClick: $.handleSendCode,
                              })}
                            >
                              {ui.text(
                                $.codeCooldown > 0
                                  ? `${$.codeCooldown}s`
                                  : $.sendingCode
                                    ? $.t('common.sending')
                                    : $.t('profile.totp.sendCode'),
                              )}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  ) : (
                    <div>
                      {
                        <label htmlFor="password" className="input-label">
                          {ui.text($.t('profile.currentPassword'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              id: 'password',
                              type: 'password',
                              autoComplete: 'current-password',
                              className: 'input',
                              placeholder: $.t('profile.totp.enterPassword'),
                            },
                            ui.control(
                              'input',
                              'password',
                              $.form.password,
                              ($next: any) => {
                                $.form.password = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  )}
                  {
                    <div className="components-user-profile-totp-disable-dialog__panel-10">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            type: 'button',
                            className: 'btn btn-secondary',
                            onClick: () => {
                              ctx.emit('close')
                            },
                          })}
                        >
                          {ui.text($.t('common.cancel'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'destructive',
                            type: 'submit',
                            className: 'btn btn-danger',
                            disabled: $.loading || !$.canSubmit,
                          })}
                        >
                          {ui.text($.loading ? $.t('common.processing') : $.t('profile.totp.confirmDisable'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </form>
              )}
            </div>
          }
        </div>
      }
    </div>
  )
})
