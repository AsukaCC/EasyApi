import { LiquidButton } from '@/components/liquid'
import { ref, onMounted, onUnmounted, nextTick, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { totpAPI } from '@/api'
import type { TotpSetupResponse } from '@/types'
import QRCode from 'qrcode'

import * as ui from '@/ui/view'

export default ui.view('TotpSetupModal', [], ['onClose', 'onSuccess'], [], (ctx) => {
  const emit = ctx.events<{
    close: []
    success: []
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()

  // Step: 0 = verify identity, 1 = QR code, 2 = verify TOTP code
  const step = ref(0)
  const methodLoading = ref(true)
  const verificationMethod = ref<'email' | 'password'>('password')
  const verifyForm = ref({ emailCode: '', password: '' })
  const sendingCode = ref(false)
  let disposed = false
  const codeCooldown = ref(0)
  const cooldownTimer = ref<ReturnType<typeof setInterval> | null>(null)

  const setupLoading = ref(false)
  const setupData = ref<TotpSetupResponse | null>(null)
  const verifying = ref(false)
  const code = ref<string[]>(['', '', '', '', '', ''])
  const inputRefs = ref<(HTMLInputElement | null)[]>([])
  const qrCodeDataUrl = ref('')

  const stepDescription = computed(() => {
    switch (step.value) {
      case 0:
        return verificationMethod.value === 'email'
          ? t('profile.totp.verifyEmailFirst')
          : t('profile.totp.verifyPasswordFirst')
      case 1:
        return t('profile.totp.setupStep1')
      case 2:
        return t('profile.totp.setupStep2')
      default:
        return ''
    }
  })

  const canProceedFromVerify = computed(() => {
    if (verificationMethod.value === 'email') {
      return verifyForm.value.emailCode.length === 6
    }
    return verifyForm.value.password.length > 0
  })

  // Generate QR code as base64 when setupData changes
  watch(
    () => setupData.value?.qr_code_url,
    async (url) => {
      if (url) {
        try {
          qrCodeDataUrl.value = await QRCode.toDataURL(url, {
            width: 200,
            margin: 2,
            color: {
              dark: '#000000',
              light: '#ffffff',
            },
          })
        } catch (err) {
          console.error('Failed to generate QR code:', err)
        }
      }
    },
    { immediate: true },
  )

  const setInputRef = (el: any, index: number) => {
    inputRefs.value[index] = el as HTMLInputElement | null
  }

  const handleCodeInput = (event: Event, index: number) => {
    const input = event.target as HTMLInputElement
    const value = input.value.replace(/[^0-9]/g, '')
    code.value[index] = value

    if (value && index < 5) {
      nextTick(() => {
        inputRefs.value[index + 1]?.focus()
      })
    }
  }

  const handleKeydown = (event: KeyboardEvent, index: number) => {
    if (event.key === 'Backspace') {
      const input = event.target as HTMLInputElement
      // If current cell is empty and not the first, move to previous cell
      if (!input.value && index > 0) {
        event.preventDefault()
        inputRefs.value[index - 1]?.focus()
      }
      // Otherwise, let the browser handle the backspace naturally
      // The input event will sync code.value via handleCodeInput
    }
  }

  const handlePaste = (event: ClipboardEvent) => {
    event.preventDefault()
    const pastedData = event.clipboardData?.getData('text') || ''
    const digits = pastedData
      .replace(/[^0-9]/g, '')
      .slice(0, 6)
      .split('')

    // Update both the ref and the input elements
    digits.forEach((digit, index) => {
      code.value[index] = digit
      if (inputRefs.value[index]) {
        inputRefs.value[index]!.value = digit
      }
    })

    // Clear remaining inputs if pasted less than 6 digits
    for (let i = digits.length; i < 6; i++) {
      code.value[i] = ''
      if (inputRefs.value[i]) {
        inputRefs.value[i]!.value = ''
      }
    }

    const focusIndex = Math.min(digits.length, 5)
    nextTick(() => {
      inputRefs.value[focusIndex]?.focus()
    })
  }

  const copySecret = async () => {
    if (setupData.value) {
      try {
        await navigator.clipboard.writeText(setupData.value.secret)
        appStore.showSuccess(t('common.copied'))
      } catch {
        appStore.showError(t('common.copyFailed'))
      }
    }
  }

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

  const handleVerifyAndSetup = async () => {
    setupLoading.value = true

    try {
      const request =
        verificationMethod.value === 'email'
          ? { email_code: verifyForm.value.emailCode }
          : { password: verifyForm.value.password }

      setupData.value = await totpAPI.initiateSetup(request)
      step.value = 1
    } catch (err: any) {
      appStore.showError(err.response?.data?.message || t('profile.totp.setupFailed'))
    } finally {
      setupLoading.value = false
    }
  }

  const handleVerify = async () => {
    const totpCode = code.value.join('')
    if (totpCode.length !== 6 || !setupData.value) return

    verifying.value = true

    try {
      await totpAPI.enable({
        totp_code: totpCode,
        setup_token: setupData.value.setup_token,
      })
      appStore.showSuccess(t('profile.totp.enableSuccess'))
      emit('success')
    } catch (err: any) {
      appStore.showError(err.response?.data?.message || t('profile.totp.verifyFailed'))
      code.value = ['', '', '', '', '', '']
      nextTick(() => {
        inputRefs.value[0]?.focus()
      })
    } finally {
      verifying.value = false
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
    stepDescription,
    methodLoading,
    verifyForm,
    sendingCode,
    codeCooldown,
    handleSendCode,
    verificationMethod,
    canProceedFromVerify,
    setupLoading,
    handleVerifyAndSetup,
    step,
    qrCodeDataUrl,
    setupData,
    copySecret,
    handleVerify,
    setInputRef,
    handleCodeInput,
    handleKeydown,
    handlePaste,
    verifying,
    code,
  })
  return () => (
    <div
      {...ui.dom({
        className: 'components-user-profile-totp-setup-modal__panel modal-overlay',
        onClick: ui.event(['self'], () => {
          ctx.emit('close')
        }),
      })}
    >
      {
        <div className="components-user-profile-totp-setup-modal__panel-2 modal-content">
          {
            <div
              {...ui.dom({
                className: 'components-user-profile-totp-setup-modal__panel-3',
                onClick: () => {
                  ctx.emit('close')
                },
              })}
            />
          }
          {
            <div className="components-user-profile-totp-setup-modal__panel-4 card-body">
              {
                <div className="components-user-profile-totp-setup-modal__panel-5">
                  {
                    <h3 className="components-user-profile-totp-setup-modal__heading">
                      {ui.text($.t('profile.totp.setupTitle'))}
                    </h3>
                  }
                  {
                    <p className="components-user-profile-totp-setup-modal__description">
                      {ui.text($.stepDescription)}
                    </p>
                  }
                </div>
              }
              {$.step === 0 ? (
                <div className="components-user-profile-totp-setup-modal__panel-6">
                  {$.methodLoading ? (
                    <div className="components-user-profile-totp-setup-modal__panel-7">
                      {<div className="components-user-profile-totp-setup-modal__panel-8" />}
                    </div>
                  ) : (
                    <>
                      {$.verificationMethod === 'email' ? (
                        <div className="components-user-profile-totp-setup-modal__panel-9">
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('profile.totp.emailCode'))}
                                </label>
                              }
                              {
                                <div className="components-user-profile-totp-setup-modal__panel-10">
                                  {
                                    <input
                                      {...ui.dom(
                                        {
                                          type: 'text',
                                          maxLength: '6',
                                          inputMode: 'numeric',
                                          className: 'components-user-profile-totp-setup-modal__field input',
                                          placeholder: $.t('profile.totp.enterEmailCode'),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.verifyForm.emailCode,
                                          ($next: any) => {
                                            $.verifyForm.emailCode = $next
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
                                          'components-user-profile-totp-setup-modal__action btn btn-secondary',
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
                          }
                        </div>
                      ) : (
                        <div className="components-user-profile-totp-setup-modal__panel-9">
                          {
                            <div>
                              {
                                <label className="input-label">
                                  {ui.text($.t('profile.currentPassword'))}
                                </label>
                              }
                              {
                                <input
                                  {...ui.dom(
                                    {
                                      type: 'password',
                                      autoComplete: 'current-password',
                                      className: 'input',
                                      placeholder: $.t('profile.totp.enterPassword'),
                                    },
                                    ui.control(
                                      'input',
                                      'password',
                                      $.verifyForm.password,
                                      ($next: any) => {
                                        $.verifyForm.password = $next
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
                      )}
                      {
                        <div className="components-user-profile-totp-setup-modal__panel-11">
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
                                type: 'button',
                                className: 'btn btn-primary',
                                disabled: !$.canProceedFromVerify || $.setupLoading,
                                onClick: $.handleVerifyAndSetup,
                              })}
                            >
                              {ui.text($.setupLoading ? $.t('common.loading') : $.t('common.next'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </>
                  )}
                </div>
              ) : null}
              {$.step === 1 ? (
                <div className="components-user-profile-totp-setup-modal__panel-6">
                  {$.setupData ? (
                    <>
                      {
                        <div className="components-user-profile-totp-setup-modal__panel-12">
                          {
                            <div className="components-user-profile-totp-setup-modal__panel-13">
                              {
                                <img
                                  {...ui.dom({
                                    src: $.qrCodeDataUrl,
                                    alt: $.t('common.qrCode'),
                                    className: 'components-user-profile-totp-setup-modal__image',
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="components-user-profile-totp-setup-modal__panel-14">
                          {
                            <p className="components-user-profile-totp-setup-modal__description-2">
                              {ui.text($.t('profile.totp.manualEntry'))}
                            </p>
                          }
                          {
                            <div className="components-user-profile-totp-setup-modal__panel-15">
                              {
                                <code className="components-user-profile-totp-setup-modal__code">
                                  {ui.text($.setupData.secret)}
                                </code>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'components-user-profile-totp-setup-modal__action-2',
                                    onClick: $.copySecret,
                                  })}
                                >
                                  {
                                    <svg
                                      {...ui.dom({
                                        className: 'components-user-profile-totp-setup-modal__icon',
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
                                          d="M15.666 3.888A2.25 2.25 0 0013.5 2.25h-3c-1.03 0-1.9.693-2.166 1.638m7.332 0c.055.194.084.4.084.612v0a.75.75 0 01-.75.75H9a.75.75 0 01-.75-.75v0c0-.212.03-.418.084-.612m7.332 0c.646.049 1.288.11 1.927.184 1.1.128 1.907 1.077 1.907 2.185V19.5a2.25 2.25 0 01-2.25 2.25H6.75A2.25 2.25 0 014.5 19.5V6.257c0-1.108.806-2.057 1.907-2.185a48.208 48.208 0 011.927-.184"
                                        />
                                      }
                                    </svg>
                                  }
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      }
                    </>
                  ) : null}
                  {
                    <div className="components-user-profile-totp-setup-modal__panel-11">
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
                            type: 'button',
                            className: 'btn btn-primary',
                            disabled: !$.setupData,
                            onClick: () => {
                              $.step = 2
                            },
                          })}
                        >
                          {ui.text($.t('common.next'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.step === 2 ? (
                <div className="components-user-profile-totp-setup-modal__panel-6">
                  {
                    <form {...ui.dom({ onSubmit: ui.event(['prevent'], $.handleVerify) })}>
                      {
                        <div className="components-user-profile-totp-setup-modal__panel-16">
                          {
                            <label className="components-user-profile-totp-setup-modal__label input-label">
                              {ui.text($.t('profile.totp.enterCode'))}
                            </label>
                          }
                          {
                            <div className="components-user-profile-totp-setup-modal__panel-17">
                              {ui.list(6, (_, index) => (
                                <input
                                  key={index}
                                  {...ui.dom({
                                    ref: (el: HTMLInputElement | null) => $.setInputRef(el, index),
                                    type: 'text',
                                    maxLength: '1',
                                    inputMode: 'numeric',
                                    pattern: '[0-9]',
                                    className: 'components-user-profile-totp-setup-modal__field-2',
                                    onInput: ($event: any) => {
                                      $.handleCodeInput($event, index)
                                    },
                                    onKeyDown: ($event: any) => {
                                      $.handleKeydown($event, index)
                                    },
                                    onPaste: $.handlePaste,
                                  })}
                                />
                              ))}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="components-user-profile-totp-setup-modal__panel-18">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                type: 'button',
                                className: 'btn btn-secondary',
                                onClick: () => {
                                  $.step = 1
                                },
                              })}
                            >
                              {ui.text($.t('common.back'))}
                            </LiquidButton>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                type: 'submit',
                                className: 'btn btn-primary',
                                disabled: $.verifying || $.code.join('').length !== 6,
                              })}
                            >
                              {ui.text($.verifying ? $.t('common.verifying') : $.t('profile.totp.verify'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </form>
                  }
                </div>
              ) : null}
            </div>
          }
        </div>
      }
    </div>
  )
})
