import { observer } from 'mobx-react-lite'
import { opsAPI } from '@/api/admin/ops'
import { useI18n } from '@/i18n'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import { useSample } from '../../gateway/useTraffic'
import type { Alerts } from '../preferences'
import { field, pair, SettingNumber, SettingSwitch } from './PreferenceFields'

type Silence = Alerts['silencing']
type Entry = NonNullable<Silence['entries']>[number]

function Until({ label, value, required, onChange }: {
  label: string
  value: string
  required?: boolean
  onChange: (timestamp: string) => void
}) {
  const time = new Date(value)
  const local = Number.isFinite(time.getTime())
    ? new Date(time.getTime() - time.getTimezoneOffset() * 60000).toISOString().slice(0, 16) : ''
  return <label className={field}>{label}
    <LiquidInput type="datetime-local" value={local} required={required} className="min-w-0 tabular-nums"
      onChange={event => {
        const next = new Date(event.currentTarget.value)
        onChange(Number.isFinite(next.getTime()) ? next.toISOString() : '')
      }} />
  </label>
}

export default observer(function OpsRuntimeSettingsCard({ value, onChange }: {
  value: Alerts
  onChange: (value: Alerts) => void
}) {
  const { t } = useI18n()
  const label = (key: string) => t('admin.ops.preferences.' + key)
  const silence = value.silencing
  const entries = silence.entries ?? []
  const update = (patch: Partial<Silence>) => onChange({ ...value, silencing: { ...silence, ...patch } })
  const edit = (index: number, patch: Partial<Entry>) => {
    update({ entries: entries.map((entry, i) => i === index ? { ...entry, ...patch } : entry) })
  }
  const rules = useSample(silence.enabled && entries.length ? 'silence' : null, 0, signal => opsAPI.listAlertRules({ signal }))
  const options = (rules.value ?? []).flatMap(rule => rule.id ? [{ value: rule.id, label: rule.name }] : [])

  return <div className="grid min-w-0 gap-4">
    <SettingNumber label={label('evaluate')} value={value.evaluation_interval_seconds} min={1} max={86400}
      onChange={n => onChange({ ...value, evaluation_interval_seconds: n ?? NaN })} />
    <div className="border-t border-border pt-4">
      <SettingSwitch label={label('silence')} checked={silence.enabled} onChange={enabled => update({ enabled })} />
    </div>
    {silence.enabled && <>
      <div className={pair}>
        <Until label={label('globalUntil')} value={silence.global_until_rfc3339}
          onChange={global_until_rfc3339 => update({ global_until_rfc3339 })} />
        <label className={field}>{label('reason')}
          <LiquidInput value={silence.global_reason} onChange={e => update({ global_reason: e.currentTarget.value })} />
        </label>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">{label('targeted')}</h3>
        <LiquidButton size="sm" variant="outline" type="button"
          onClick={() => update({ entries: [...entries, { until_rfc3339: '', reason: '', severities: [] }] })}>
          <Icon name="plus" size="sm" />{label('add')}
        </LiquidButton>
      </div>
      {rules.failed && <p role="alert" className="text-sm text-destructive">{label('rulesUnavailable')}</p>}
      {entries.map((entry, index) => {
        const selected = entry.rule_id
        const levels = entry.severities ?? []
        const choices = selected && !options.some(rule => rule.value === selected)
          ? [...options, { value: selected, label: selected }] : options
        return <div key={index} className="grid min-w-0 gap-3 rounded-lg border border-border bg-muted/20 p-3">
          <div className={pair}>
            <div className={field}>
              {label('rule')}
              <Select ariaLabel={label('rule')} modelValue={selected ?? ''}
                options={[{ value: '', label: label('allRules') }, ...choices]}
                onUpdateModelValue={(id: string) => edit(index, { rule_id: id || undefined })} />
            </div>
            <Until label={label('until')} required value={entry.until_rfc3339}
              onChange={until_rfc3339 => edit(index, { until_rfc3339 })} />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="mr-1 text-xs text-muted-foreground">{label('levels')}</span>
            {Array.from(new Set(['P0', 'P1', 'P2', 'P3', ...levels])).map(level => (
              <LiquidButton key={level} type="button" size="sm" aria-pressed={levels.includes(level)}
                variant={levels.includes(level) ? 'default' : 'outline'}
                onClick={() => edit(index, { severities: levels.includes(level)
                  ? levels.filter(v => v !== level) : [...levels, level] })}>{level}</LiquidButton>
            ))}
            <LiquidButton type="button" size="icon-sm" variant="ghost" aria-label={label('remove')}
              className="ml-auto text-destructive" onClick={() => update({ entries: entries.filter((_, i) => i !== index) })}>
              <Icon name="trash" size="sm" />
            </LiquidButton>
          </div>
          <LiquidInput value={entry.reason} aria-label={label('reason')} placeholder={label('reason')}
            onChange={event => edit(index, { reason: event.currentTarget.value })} />
        </div>
      })}
    </>}
  </div>
})
