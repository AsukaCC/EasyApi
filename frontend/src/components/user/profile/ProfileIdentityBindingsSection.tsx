import PasswordStrength from '@/components/auth/PasswordStrength'
import { passwordIssue } from '@/utils/passwordPolicy'
import { useState, type FormEvent } from 'react'
import { observer } from 'mobx-react-lite'
import { LiquidBadge, LiquidButton, LiquidCard, LiquidInput, LiquidLabel } from '@/components/liquid'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import { bindEmailIdentity, sendEmailBindingCode, startOAuthBinding, unbindAuthIdentity } from '@/api/user'
import { useAppStore } from '@/stores/app'
import { useProfileSignIn } from './useProfileSignIn'
import { useI18n } from '@/i18n'
import { extractApiErrorMessage } from '@/utils/apiError'
import type { User } from '@/types'

export default observer(function ProfileIdentityBindingsSection({ user }: { user: User }) {
  const { t } = useI18n()
  const app = useAppStore()
  const signInAgain = useProfileSignIn()
  const [busy, setBusy] = useState<'send' | 'save' | 'link' | 'unlink' | null>(null)
  const [editing, setEditing] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const [email, setEmail] = useState('')
  const [code, setCode] = useState('')
  const [password, setPassword] = useState('')
  const emailBound = user.email_bound ?? Boolean(user.email)
  const status = user.auth_bindings?.google
  const google = typeof status === 'object' ? status : undefined
  const blocked = busy !== null

  function toggleEmail() {
    setEmail('')
    setCode('')
    setPassword('')
    setEditing(!editing)
  }

  async function run(action: NonNullable<typeof busy>, task: () => Promise<void>) {
    if (blocked) return
    setBusy(action)
    try {
      await task()
    } catch (error) {
      app.showError(extractApiErrorMessage(error, t('profile.authBindings.failed')))
    } finally {
      setBusy(null)
    }
  }

  function saveEmail(event: FormEvent) {
    event.preventDefault()
    if (!emailBound && passwordIssue(password)) return
    void run('save', async () => {
      await bindEmailIdentity({ email: email.trim(), verify_code: code.trim(), password })
      toggleEmail()
      app.showSuccess(t('profile.signInAgain'))
      await signInAgain()
    })
  }

  function link() {
    void run('link', async () => {
      const { authorize_url } = await startOAuthBinding()
      window.location.assign(authorize_url)
    })
  }

  function unlink() {
    setConfirm(false)
    void run('unlink', async () => {
      await unbindAuthIdentity('google')
      app.showSuccess(t('profile.signInAgain'))
      await signInAgain()
    })
  }

  function badge(bound: boolean) {
    return (
      <LiquidBadge size="sm" variant={bound ? 'success' : 'secondary'}>
        {t(bound ? 'profile.authBindings.status.bound' : 'profile.authBindings.status.notBound')}
      </LiquidBadge>
    )
  }

  return (
    <LiquidCard glass={false} className="gap-4 p-5" data-testid="profile-auth-bindings-panel">
      <h2 className="text-base font-semibold">{t('profile.authBindings.title')}</h2>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0 space-y-1">
          <div className="flex items-center gap-2 text-sm font-medium">{t('profile.email')}{badge(emailBound)}</div>
          {emailBound && <p className="break-all text-sm text-muted-foreground">{user.email}</p>}
        </div>
        <LiquidButton variant="outline" disabled={blocked} onClick={toggleEmail} aria-expanded={editing}>
          {t(editing ? 'common.cancel' : emailBound ? 'profile.authBindings.manageEmailAction' : 'profile.authBindings.confirmEmailBindAction')}
        </LiquidButton>
      </div>
      {editing && (
        <form onSubmit={saveEmail} className="grid min-w-0 gap-3 rounded-xl bg-muted/50 p-3 sm:grid-cols-2">
          <div className="flex min-w-0 items-end gap-2 sm:col-span-2">
            <div className="min-w-0 flex-1 space-y-1.5">
              <LiquidLabel htmlFor="binding-email">{t('profile.email')}</LiquidLabel>
              <LiquidInput id="binding-email" type="email" required autoComplete="email" value={email}
                placeholder={t('profile.authBindings.emailPlaceholder')} disabled={blocked}
                onChange={event => setEmail(event.currentTarget.value)} />
            </div>
            <LiquidButton type="button" variant="outline" disabled={blocked || !email.trim()} loading={busy === 'send'}
              onClick={event => {
                if (!event.currentTarget.form?.querySelector<HTMLInputElement>('#binding-email')?.reportValidity()) return
                void run('send', async () => {
                  await sendEmailBindingCode(email.trim())
                  app.showSuccess(t('profile.authBindings.codeSentTo', { email: email.trim() }))
                })
              }}>
              {t('profile.authBindings.sendCodeAction')}
            </LiquidButton>
          </div>
          <div className="min-w-0 space-y-1.5">
            <LiquidLabel htmlFor="binding-code">{t('profile.authBindings.codePlaceholder')}</LiquidLabel>
            <LiquidInput id="binding-code" required autoComplete="one-time-code" value={code}
              disabled={blocked} onChange={event => setCode(event.currentTarget.value)} />
          </div>
          <div className="min-w-0 space-y-1.5">
            <LiquidLabel htmlFor="binding-password">
              {t(emailBound ? 'profile.currentPassword' : 'profile.authBindings.passwordPlaceholder')}
            </LiquidLabel>
            <LiquidInput id="binding-password" type="password" required value={password} disabled={blocked}
              autoComplete={emailBound ? 'current-password' : 'new-password'}
              aria-invalid={!emailBound && Boolean(password && passwordIssue(password))}
              aria-describedby={emailBound ? undefined : 'binding-password-hint'}
              onChange={event => setPassword(event.currentTarget.value)} />
            {!emailBound && <PasswordStrength id="binding-password-hint" value={password} />}
          </div>
          <div className="flex justify-end sm:col-span-2">
            <LiquidButton type="submit" disabled={blocked || (!emailBound && Boolean(passwordIssue(password)))} loading={busy === 'save'}>
              {t(emailBound ? 'profile.authBindings.confirmEmailReplaceAction' : 'profile.authBindings.confirmEmailBindAction')}
            </LiquidButton>
          </div>
        </form>
      )}
      {google && (
        <div className="flex flex-wrap items-center justify-between gap-3 border-t pt-4">
          <div className="min-w-0 space-y-1">
            <div className="flex items-center gap-2 text-sm font-medium">Google{badge(!!google.bound)}</div>
            {google.display_name && <p className="break-all text-sm text-muted-foreground">{google.display_name}</p>}
            {google.bound && !google.can_unbind && (
              <p className="text-xs text-muted-foreground">{t('profile.authBindings.lastMethod')}</p>
            )}
          </div>
          {google.can_bind && <LiquidButton variant="outline" disabled={blocked} loading={busy === 'link'} onClick={link}>
            {t('profile.authBindings.bindAction', { providerName: 'Google' })}
          </LiquidButton>}
          {google.can_unbind && <LiquidButton variant="outline" disabled={blocked} loading={busy === 'unlink'} onClick={() => setConfirm(true)}>
            {t('profile.authBindings.unbindAction')}
          </LiquidButton>}
        </div>
      )}
      {confirm && <ConfirmDialog show danger title={t('profile.authBindings.unlinkGoogle')}
        message={t('profile.authBindings.unlinkWarning')} confirmText={t('profile.authBindings.unbindAction')}
        onConfirm={unlink} onCancel={() => setConfirm(false)} />}
    </LiquidCard>
  )
})
