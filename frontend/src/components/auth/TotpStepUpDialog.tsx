import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref, watch, nextTick } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores'
import { totpAPI } from '@/api'
import type { StepUpController } from '@/composables/useStepUp'

import * as ui from '@/ui/view'

export default ui.view('TotpStepUpDialog', ['controller'], [], [], (ctx) => {
  const props = ctx.inputs<{
    controller: StepUpController
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()

  const verifying = ref(false)
  const code = ref<string[]>(['', '', '', '', '', ''])
  const inputRefs = ref<(HTMLInputElement | null)[]>([])
  const hiddenOtpInputRef = ref<HTMLInputElement | null>(null)

  // Focus the first cell whenever the dialog opens.
  watch(
    () => props.controller.visible.value,
    (open) => {
      if (open) {
        resetInputs()
        nextTick(() => inputRefs.value[0]?.focus())
      }
    },
  )

  // Auto-submit once 6 digits are entered.
  watch(
    () => code.value.join(''),
    (newCode) => {
      if (newCode.length === 6 && !verifying.value) {
        submit(newCode)
      }
    },
  )

  async function submit(otp: string) {
    verifying.value = true
    try {
      await totpAPI.stepUp(otp)
      verifying.value = false
      resetInputs()
      props.controller.onVerified()
    } catch (err: any) {
      verifying.value = false
      appStore.showError(err?.message || t('stepUp.verifyFailed'))
      resetInputs()
      nextTick(() => inputRefs.value[0]?.focus())
    }
  }

  function resetInputs() {
    code.value = ['', '', '', '', '', '']
    inputRefs.value.forEach((input) => {
      if (input) input.value = ''
    })
    if (hiddenOtpInputRef.value) hiddenOtpInputRef.value.value = ''
  }

  function handleCancel() {
    if (verifying.value) return
    props.controller.onCancel()
  }

  const setInputRef = (el: any, index: number) => {
    inputRefs.value[index] = el as HTMLInputElement | null
  }

  const handleCodeInput = (event: Event, index: number) => {
    const input = event.target as HTMLInputElement
    const value = input.value.replace(/[^0-9]/g, '')
    code.value[index] = value
    if (value && index < 5) {
      nextTick(() => inputRefs.value[index + 1]?.focus())
    }
  }

  const handleHiddenOtpInput = (event: Event) => {
    const input = event.target as HTMLInputElement
    const digits = input.value
      .replace(/[^0-9]/g, '')
      .slice(0, 6)
      .split('')
    for (let i = 0; i < 6; i++) {
      code.value[i] = digits[i] || ''
      if (inputRefs.value[i]) inputRefs.value[i]!.value = digits[i] || ''
    }
  }

  const handleKeydown = (event: KeyboardEvent, index: number) => {
    if (event.key === 'Backspace') {
      const input = event.target as HTMLInputElement
      if (!input.value && index > 0) {
        event.preventDefault()
        inputRefs.value[index - 1]?.focus()
      }
    }
  }

  const handlePaste = (event: ClipboardEvent) => {
    event.preventDefault()
    const pastedData = event.clipboardData?.getData('text') || ''
    const digits = pastedData
      .replace(/[^0-9]/g, '')
      .slice(0, 6)
      .split('')
    for (let i = 0; i < 6; i++) {
      code.value[i] = digits[i] || ''
      if (inputRefs.value[i]) inputRefs.value[i]!.value = digits[i] || ''
    }
    const focusIndex = Math.min(digits.length, 5)
    nextTick(() => inputRefs.value[focusIndex]?.focus())
  }

  const $ = ui.bindings({
    handleCancel,
    t,
    handleHiddenOtpInput,
    setInputRef,
    verifying,
    handleCodeInput,
    handleKeydown,
    handlePaste,
  })
  return () =>
    ctx.props.controller.visible.value ? (
      <div className="components-auth-totp-step-up-dialog__panel">
        {
          <div className="components-auth-totp-step-up-dialog__panel-2">
            {
              <div
                {...ui.dom({
                  className: 'components-auth-totp-step-up-dialog__panel-3',
                  onClick: $.handleCancel,
                })}
              />
            }
            {
              <div className="components-auth-totp-step-up-dialog__panel-4 card-body">
                {
                  <div className="components-auth-totp-step-up-dialog__panel-5">
                    {
                      <div className="components-auth-totp-step-up-dialog__panel-6">
                        {
                          <svg
                            {...ui.dom({
                              className: 'components-auth-totp-step-up-dialog__icon',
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
                                d="M16.5 10.5V6.75a4.5 4.5 0 10-9 0v3.75m-.75 11.25h10.5a2.25 2.25 0 002.25-2.25v-6.75a2.25 2.25 0 00-2.25-2.25H6.75a2.25 2.25 0 00-2.25 2.25v6.75a2.25 2.25 0 002.25 2.25z"
                              />
                            }
                          </svg>
                        }
                      </div>
                    }
                    {
                      <h3 className="components-auth-totp-step-up-dialog__heading">
                        {ui.text($.t('stepUp.title'))}
                      </h3>
                    }
                    {
                      <p className="components-auth-totp-step-up-dialog__description">
                        {ui.text($.t('stepUp.hint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <div className="components-auth-totp-step-up-dialog__panel-7">
                    {
                      <LiquidInput
                        {...ui.dom({
                          ref: ctx.attach('hiddenOtpInputRef', hiddenOtpInputRef),
                          type: 'text',
                          inputMode: 'numeric',
                          autoComplete: 'one-time-code',
                          maxLength: '6',
                          className: 'components-auth-totp-step-up-dialog__field',
                          'aria-hidden': 'true',
                          tabIndex: '-1',
                          onInput: $.handleHiddenOtpInput,
                        })}
                      />
                    }
                    {
                      <div className="components-auth-totp-step-up-dialog__panel-8">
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
                              className: 'components-auth-totp-step-up-dialog__field-2',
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
                      <div className="components-auth-totp-step-up-dialog__panel-9">
                        {<div className="components-auth-totp-step-up-dialog__panel-10" />}{' '}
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
                      className: 'components-auth-totp-step-up-dialog__action',
                      disabled: $.verifying,
                      onClick: $.handleCancel,
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
              </div>
            }
          </div>
        }
      </div>
    ) : null
})
