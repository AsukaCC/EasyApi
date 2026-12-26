import { observer } from 'mobx-react-lite'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'

type Mode = 'whitelist' | 'mapping'

export default observer(function ModelRestrictionMode({ value, onChange }: {
  value: Mode
  onChange: (mode: Mode) => void
}) {
  const { t } = useI18n()
  return (
    <div role="group" aria-label={t('admin.accounts.modelRestriction')}
      className="mb-2 grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,9rem),1fr))] gap-1 rounded-xl bg-muted p-1">
      {(['whitelist', 'mapping'] as const).map(mode => (
        <LiquidButton key={mode} type="button" variant={value === mode ? 'outline' : 'ghost'} size="sm"
          className="h-auto min-h-8 w-full min-w-0 whitespace-normal" aria-pressed={value === mode}
          onClick={() => onChange(mode)}>
          {t(mode === 'whitelist' ? 'admin.accounts.modelWhitelist' : 'admin.accounts.modelMapping')}
        </LiquidButton>
      ))}
    </div>
  )
})
