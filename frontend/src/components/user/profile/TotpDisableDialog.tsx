import { useEffect, useId, useRef, useState, type FormEvent } from 'react'
import { observer } from 'mobx-react-lite'
import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import { TotpCodeFields } from '@/components/auth/TotpFields'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { totpAPI } from '@/api'
import { totpErrorKey } from '@/utils/totpError'

interface Props {
  onClose: () => void
  onSuccess: () => void
}

export default observer(function TotpDisableDialog({ onClose, onSuccess }: Props) {
  const { t } = useI18n()
  const app = useAppStore()
  const formId = useId()
  const passwordId = useId()
  const passwordField = useRef<HTMLInputElement>(null)
  const [password, setPassword] = useState('')
  const [digits, setDigits] = useState<string[]>([])
  const [loading, setLoading] = useState(false)
  const [errorKey, setErrorKey] = useState('')
  const code = digits.join('')
  const canSubmit = !loading && password.length > 0 && /^[0-9]{6}$/.test(code)
  const wrongPassword = errorKey === 'profile.totp.passwordIncorrect'

  useEffect(() => {
    if (wrongPassword && !loading) passwordField.current?.focus()
  }, [loading, wrongPassword])

  async function submit(event: FormEvent) {
    event.preventDefault()
    if (!canSubmit) return
    setLoading(true)
    try {
      await totpAPI.disable({ password, totp_code: code })
      app.showSuccess(t('profile.totp.disableSuccess'))
      onSuccess()
    } catch (error) {
      const key = totpErrorKey(error, 'profile.totp.disableFailed')
      setErrorKey(key)
      if (key === 'profile.totp.passwordIncorrect') setPassword('')
      setDigits([])
    } finally {
      setLoading(false)
    }
  }

  return (
    <BaseDialog show width="narrow" title={t('profile.totp.disableTitle')} showCloseButton={false}
      closeOnClickOutside={!loading} onClose={() => { if (!loading) onClose() }}
      slots={{ footer: () => (
        <div className="flex flex-wrap justify-end gap-2">
          <LiquidButton type="button" variant="outline" disabled={loading} onClick={onClose}>
            {t('common.cancel')}
          </LiquidButton>
          <LiquidButton type="submit" form={formId} disabled={!canSubmit}>
            {t(loading ? 'common.processing' : 'profile.totp.confirmDisable')}
          </LiquidButton>
        </div>
      ) }}>
      <form id={formId} className="grid min-w-0 gap-4" onSubmit={submit}>
        <p className="text-sm text-muted-foreground">{t('profile.totp.disableWarning')}</p>
        <div className="grid min-w-0 gap-2">
          <LiquidLabel htmlFor={passwordId}>{t('profile.currentPassword')}</LiquidLabel>
          <LiquidInput id={passwordId} ref={passwordField} type="password" autoComplete="current-password"
            placeholder={t('profile.totp.enterPassword')} value={password} required disabled={loading}
            onChange={event => { setPassword(event.currentTarget.value); if (wrongPassword) setErrorKey('') }} />
        </div>
        <div className="grid min-w-0 gap-2">
          <span className="text-sm font-medium">{t('profile.totp.authenticatorCode')}</span>
          <TotpCodeFields autoFocus={!!errorKey && !wrongPassword} disabled={loading} digits={digits}
            onChange={next => { setDigits(next); if (!wrongPassword) setErrorKey('') }} />
        </div>
        {errorKey && <p role="alert" className="text-sm text-destructive">{t(errorKey)}</p>}
      </form>
    </BaseDialog>
  )
})
