import { useId } from 'react'
import { observer } from 'mobx-react-lite'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import PasswordStrength from '@/components/auth/PasswordStrength'
import Icon from '@/components/icons/Icon'
import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import { useClipboard } from '@/composables/useClipboard'
import { useI18n } from '@/i18n'
import { generatePassword, passwordIssue } from '@/utils/passwordPolicy'

interface Props {
  value: string
  onChange: (value: string) => void
  disabled: boolean
  optional?: boolean
}

export default observer(function UserPasswordField({ value, onChange, disabled, optional }: Props) {
  const { t } = useI18n()
  const id = useId()
  const hint = id + '-hint'
  const { copyToClipboard } = useClipboard()
  return (
    <div className="grid min-w-0 gap-1.5">
      <LiquidLabel htmlFor={id}>{t('admin.users.password')}</LiquidLabel>
      <div className="flex min-w-0 items-center gap-2">
        <div className="min-w-0 flex-1">
          <LiquidInput id={id} type="password" autoComplete="new-password" value={value}
            disabled={disabled} required={!optional} aria-describedby={hint}
            aria-invalid={Boolean(value && passwordIssue(value))}
            placeholder={t(optional ? 'admin.users.enterNewPassword' : 'admin.users.enterPassword')}
            onChange={event => onChange(event.currentTarget.value)} />
        </div>
        <Tooltip>
          <TooltipTrigger render={
            <LiquidButton type="button" variant="outline" size="icon-sm" disabled={disabled}
              aria-label={t('admin.users.generatePassword')} onClick={() => onChange(generatePassword())}>
              <Icon name="refresh" size="sm" />
            </LiquidButton>
          } />
          <TooltipContent>{t('admin.users.generatePassword')}</TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger render={
            <LiquidButton type="button" variant="outline" size="icon-sm" disabled={disabled || !value}
              aria-label={t('admin.users.copyPassword')}
              onClick={() => void copyToClipboard(value, t('admin.users.passwordCopied'))}>
              <Icon name="copy" size="sm" />
            </LiquidButton>
          } />
          <TooltipContent>{t('admin.users.copyPassword')}</TooltipContent>
        </Tooltip>
      </div>
      <PasswordStrength id={hint} value={value} />
    </div>
  )
})
