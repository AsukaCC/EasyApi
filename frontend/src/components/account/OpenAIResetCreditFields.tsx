import { LiquidInput, LiquidSelect, LiquidSwitch } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { weeklyResetOptions, type ResetCreditOptions } from './openaiResetCredit'
import * as ui from '@/ui/view'

export default ui.view('OpenAIResetCreditFields', ['modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  const { t, locale } = useI18n()
  const options = ctx.model<ResetCreditOptions>('modelValue', { required: true })
  const label = (key: string) => t('admin.accounts.openai.' + key)
  const fieldClass = 'grid min-w-0 content-start gap-1.5 text-sm'

  function update(patch: Partial<ResetCreditOptions>) {
    options.value = { ...options.value, ...patch }
  }

  function limit(key: 'leadMinutes' | 'weeklyRemaining', title: string, max: number) {
    return (
      <label className={fieldClass}>
        {title}
        <LiquidInput type="number" min={0} max={max} step={key === 'leadMinutes' ? 1 : 'any'}
          value={options.value[key] ?? ''} placeholder={label('resetCreditInherit')}
          onChange={event => update({ [key]: event.currentTarget.value === '' ? null : event.currentTarget.valueAsNumber })} />
      </label>
    )
  }

  return () => (
    <div className="mb-4 grid gap-3 text-foreground">
      <label className="flex items-center gap-2">
        <LiquidSwitch checked={options.value.enabled} onCheckedChange={enabled => update({ enabled })} />
        {label('autoResetCredit')}
      </label>
      {options.value.enabled && <>
        {limit('leadMinutes', label('resetCreditLead'), 10080)}
        <label className="flex items-center gap-2 text-sm">
          <LiquidSwitch checked={options.value.use7d} onCheckedChange={use7d => update({ use7d })} />
          {label('resetCreditWeekly')}
        </label>
        {options.value.use7d && <div className="grid min-w-0 gap-3 sm:grid-cols-[2fr_3fr]">
          {limit('weeklyRemaining', label('resetCreditRemaining'), 100)}
          <div className={fieldClass}>
            {label('resetCreditDays')}
            <LiquidSelect className="w-full min-w-0" label={label('resetCreditDays')}
              value={String(options.value.minResetDays ?? 'inherit')}
              options={[
                { value: 'inherit', label: label('resetCreditInherit') },
                ...weeklyResetOptions((zh, en) => locale.value === 'zh' ? zh : en),
              ]}
              onChange={value => update({ minResetDays: value === 'inherit' ? null : Number(value) })} />
          </div>
        </div>}
      </>}
    </div>
  )
})
