import { useEffect, useId, useRef, type ChangeEvent, type ClipboardEvent } from 'react'
import { observer } from 'mobx-react-lite'
import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import { useI18n } from '@/i18n'

interface CodeProps {
  autoFocus?: boolean
  disabled?: boolean
  digits: readonly string[]
  onChange: (digits: string[]) => void
}

const codeLength = 6

function normalizeDigits(value: string) {
  return value
    .replace(/[０-９]/g, digit => String.fromCharCode(digit.charCodeAt(0) - 0xfee0))
    .replace(/[\s\u200b-\u200f\u2060\u2066-\u2069-]/gu, '')
}

export function TotpCodeFields({ autoFocus = true, disabled, digits, onChange }: CodeProps) {
  const { t } = useI18n()
  const label = t('auth.totp.enterCode')
  const inputs = useRef<(HTMLInputElement | null)[]>([])
  const empty = !digits.some(Boolean)

  useEffect(() => {
    if (autoFocus && !disabled && empty) inputs.current[0]?.focus()
  }, [autoFocus, disabled, empty])

  // Replace all slots in one update so a partial paste never reuses stale digits.
  function replaceCode(text: string) {
    const value = normalizeDigits(text)
    if (disabled || !/^[0-9]+$/.test(value) || value.length > codeLength) return
    onChange(value.split(''))
    inputs.current[Math.min(value.length, codeLength - 1)]?.focus()
  }

  function handlePaste(event: ClipboardEvent<HTMLDivElement>) {
    const text = event.clipboardData?.getData('text/plain') || event.clipboardData?.getData('text')
    if (!text) return
    event.preventDefault()
    replaceCode(text)
  }

  function changeDigit(event: ChangeEvent<HTMLInputElement>, index: number) {
    if (disabled) return
    // Some webviews insert text without a paste event. Native maxlength would
    // truncate the code before we see it, including spaces from authenticators.
    const inserted = (event.nativeEvent as InputEvent).data
    const raw = inserted || event.currentTarget.value
    if (raw.length > 1) {
      replaceCode(raw)
      return
    }
    const digit = normalizeDigits(raw)
    if (raw && !/^[0-9]$/.test(digit)) return
    const next = [...digits]
    next[index] = digit
    onChange(next)
    if (digit) inputs.current[index + 1]?.focus()
  }

  return (
    <div role="group" aria-label={label} className="relative mx-auto grid w-full max-w-72 grid-cols-6 gap-1.5"
      dir="ltr" onPaste={handlePaste}>
      <LiquidInput type="text" inputMode="numeric" autoComplete="one-time-code"
        className="pointer-events-none absolute size-px border-0 p-0 opacity-0 pointer-coarse:h-px"
        aria-hidden tabIndex={-1} disabled={disabled} value="" onChange={event => replaceCode(event.currentTarget.value)} />
      {Array.from({ length: codeLength }, (_, index) => (
        <LiquidInput key={index} type="text" inputMode="numeric" pattern="[0-9]" autoComplete="off"
          ref={input => { inputs.current[index] = input }} aria-label={label + ' ' + (index + 1) + '/' + codeLength}
          className="h-12 min-w-0 px-0 text-center text-lg font-semibold tabular-nums md:text-lg"
          disabled={disabled} value={digits[index] ?? ''} onChange={event => changeDigit(event, index)}
          onFocus={event => event.currentTarget.select()}
          onKeyDown={event => {
            if (event.key === 'Backspace' && index > 0 && !event.currentTarget.value) {
              event.preventDefault()
              inputs.current[index - 1]?.focus()
            }
          }} />
      ))}
    </div>
  )
}

interface VerificationProps {
  method: 'email' | 'password'
  form: { emailCode: string; password: string }
  sending: boolean
  cooldown: number
  onSend: () => void
}

export const TotpVerificationField = observer(function TotpVerificationField({
  method, form, sending, cooldown, onSend,
}: VerificationProps) {
  const { t } = useI18n()
  const id = useId()
  const email = method === 'email'
  return (
    <div className="grid min-w-0 gap-2">
      <LiquidLabel htmlFor={id}>{t(email ? 'profile.totp.emailCode' : 'profile.currentPassword')}</LiquidLabel>
      {email ? (
        <div className="flex min-w-0 flex-wrap gap-2">
          <LiquidInput type="text" id={id} inputMode="numeric" autoComplete="one-time-code"
            className="min-w-0 flex-1 basis-36" maxLength={6} value={form.emailCode}
            placeholder={t('profile.totp.enterEmailCode')} onChange={event => { form.emailCode = event.currentTarget.value }} />
          <LiquidButton type="button" variant="outline" disabled={sending || cooldown > 0} onClick={onSend}>
            {cooldown > 0 ? cooldown + 's' : t(sending ? 'common.sending' : 'profile.totp.sendCode')}
          </LiquidButton>
        </div>
      ) : (
        <LiquidInput type="password" id={id} passwordToggle={false} autoComplete="current-password" value={form.password}
          placeholder={t('profile.totp.enterPassword')} onChange={event => { form.password = event.currentTarget.value }} />
      )}
    </div>
  )
})
