import { LiquidButton, LiquidInput } from '@/components/liquid'
import { Dialog, DialogContent } from '@asukacc/liquid-sc/dialog'
import { ref, watch, nextTick, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores'

import * as ui from '@/ui/view'

export default ui.view(
  'TotpLoginModal',
  ['tempToken', 'userEmailMasked'],
  ['onVerify', 'onCancel'],
  [],
  (ctx) => {
    ctx.inputs<{
      tempToken: string
      userEmailMasked?: string
    }>()

    const emit = ctx.events<{
      verify: [code: string]
      cancel: []
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()

    const verifying = ref(false)
    const code = ref<string[]>(['', '', '', '', '', ''])
    const inputRefs = ref<(HTMLInputElement | null)[]>([])
    const hiddenOtpInputRef = ref<HTMLInputElement | null>(null)

    // Watch for code changes and auto-submit when 6 digits are entered
    watch(
      () => code.value.join(''),
      (newCode) => {
        if (newCode.length === 6 && !verifying.value) {
          emit('verify', newCode)
        }
      },
    )

    const exposedHandle = ctx.expose({
      setVerifying: (value: boolean) => {
        verifying.value = value
      },
      setError: (message: string) => {
        if (message) {
          appStore.showError(message)
        }
        code.value = ['', '', '', '', '', '']
        // Clear input DOM values
        inputRefs.value.forEach((input) => {
          if (input) input.value = ''
        })
        // Clear hidden autofill input
        if (hiddenOtpInputRef.value) {
          hiddenOtpInputRef.value.value = ''
        }
        nextTick(() => {
          inputRefs.value[0]?.focus()
        })
      },
    })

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

    // Handle autofill from password managers via the hidden autocomplete="one-time-code" input
    const handleHiddenOtpInput = (event: Event) => {
      const input = event.target as HTMLInputElement
      const digits = input.value
        .replace(/[^0-9]/g, '')
        .slice(0, 6)
        .split('')

      digits.forEach((digit, i) => {
        code.value[i] = digit
        if (inputRefs.value[i]) {
          inputRefs.value[i]!.value = digit
        }
      })

      for (let i = digits.length; i < 6; i++) {
        code.value[i] = ''
        if (inputRefs.value[i]) {
          inputRefs.value[i]!.value = ''
        }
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

    onMounted(() => {
      nextTick(() => {
        inputRefs.value[0]?.focus()
      })
    })

    const $ = ui.bindings({
      t,
      handleHiddenOtpInput,
      setInputRef,
      verifying,
      handleCodeInput,
      handleKeydown,
      handlePaste,
    })
    return Object.assign(
      () => (
        <Dialog
          open={true}
          onOpenChange={(open) => {
            if (!open && !$.verifying) ctx.emit('cancel')
          }}
        >
          <DialogContent
            showCloseButton={false}
            className="components-auth-totp-login-modal__panel-2 max-w-md p-0 overflow-hidden"
          >
            {<div className="components-auth-totp-login-modal__panel-3" />}
              {
                <div className="components-auth-totp-login-modal__panel-4 card-body">
                  {
                    <div className="components-auth-totp-login-modal__panel-5">
                      {
                        <div className="components-auth-totp-login-modal__panel-6">
                          {
                            <svg
                              {...ui.dom({
                                className: 'components-auth-totp-login-modal__icon',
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
                                  d="M9 12.75L11.25 15 15 9.75m-3-7.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285z"
                                />
                              }
                            </svg>
                          }
                        </div>
                      }
                      {
                        <h3 className="components-auth-totp-login-modal__heading">
                          {ui.text($.t('profile.totp.loginTitle'))}
                        </h3>
                      }
                      {
                        <p className="components-auth-totp-login-modal__description">
                          {ui.text($.t('profile.totp.loginHint'))}
                        </p>
                      }
                      {ctx.props.userEmailMasked ? (
                        <p className="components-auth-totp-login-modal__description-2">
                          {ui.text(ctx.props.userEmailMasked)}
                        </p>
                      ) : null}
                    </div>
                  }
                  {
                    <div className="components-auth-totp-login-modal__panel-7">
                      {
                        <LiquidInput
                          {...ui.dom({
                            ref: ctx.attach('hiddenOtpInputRef', hiddenOtpInputRef),
                            type: 'text',
                            inputMode: 'numeric',
                            autoComplete: 'one-time-code',
                            maxLength: '6',
                            className: 'components-auth-totp-login-modal__field',
                            'aria-hidden': 'true',
                            tabIndex: '-1',
                            onInput: $.handleHiddenOtpInput,
                          })}
                        />
                      }
                      {
                        <div className="components-auth-totp-login-modal__panel-8">
                          {ui.list(6, (_, index) => (
                            <LiquidInput
                              key={index}
                              {...ui.dom({
                                ref: (el: HTMLInputElement | null) => $.setInputRef(el, index),
                                type: 'text',
                                maxLength: '1',
                                inputMode: 'numeric',
                                pattern: '[0-9]',
                                autoComplete: 'off',
                                className: 'components-auth-totp-login-modal__field-2',
                                disabled: $.verifying,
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
                      {$.verifying ? (
                        <div className="components-auth-totp-login-modal__panel-9">
                          {<div className="components-auth-totp-login-modal__panel-10" />}{' '}
                          {ui.text($.t('common.verifying'))}
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: 'components-auth-totp-login-modal__action',
                        disabled: $.verifying,
                        onClick: () => {
                          ctx.emit('cancel')
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                </div>
              }
            </DialogContent>
        </Dialog>
      ),
      { handle: exposedHandle },
    )
  },
)
