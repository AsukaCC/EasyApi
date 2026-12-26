import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { passwordIssue } from '@/utils/passwordPolicy'

const levels = [
  { label: 'auth.passwordWeak', color: 'bg-destructive' },
  { label: 'auth.passwordMedium', color: 'bg-amber-500' },
  { label: 'auth.passwordStrong', color: 'bg-emerald-500' },
]

export default observer(function PasswordStrength({ id, value }: { id: string; value: string }) {
  const { t } = useI18n()
  const issue = passwordIssue(value)
  const level = issue ? 0 : Array.from(value).length >= 12 ? 2 : 1

  return (
    <div id={id} role="status" aria-atomic="true"
      className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
      {!value ? t('auth.passwordHint') : (
        <>
          <span className="inline-flex shrink-0 items-center gap-1.5 font-medium text-foreground">
            <span aria-hidden="true" className="flex gap-0.5">
              {levels.map(({ label }, index) => (
                <span key={label} className={`h-1 w-3 rounded-full ${index <= level ? levels[level].color : 'bg-border'}`} />
              ))}
            </span>
            {t(levels[level].label)}
          </span>
          {issue && <span>{t(issue)}</span>}
        </>
      )}
    </div>
  )
})
