import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { LiquidTextarea } from '@/components/liquid'
import Select from '@/components/common/Select'
import { field, pair, SettingNumber, SettingSwitch } from './PreferenceFields'
import type { Mail } from '../preferences'

export default observer(function OpsEmailNotificationCard({ value, onChange }: {
  value: Mail
  onChange: (value: Mail) => void
}) {
  const { t } = useI18n()
  const label = (key: string) => t('admin.ops.preferences.' + key)
  const change = (patch: Partial<Mail>) => onChange({ ...value, ...patch })
  return <div className="grid min-w-0 gap-4">
    <SettingSwitch label={label('mailEnabled')} checked={value.enabled} onChange={enabled => change({ enabled })} />
    <label className={field}>{label('recipients')}
      <LiquidTextarea rows={3} value={value.recipients} placeholder={label('recipientsHint')}
        onChange={event => change({ recipients: event.currentTarget.value })} />
    </label>
    <div className={pair}>
      <div className={field}>
        {label('severity')}
        <Select ariaLabel={label('severity')} modelValue={value.min_severity === 'info' ? '' : value.min_severity}
          options={['', 'warning', 'critical'].map(level => ({ value: level, label: label(level || 'all') }))}
          onUpdateModelValue={(min_severity: Mail['min_severity']) => change({ min_severity })} />
      </div>
      <SettingNumber label={label('rate')} value={value.rate_limit_per_hour}
        onChange={n => change({ rate_limit_per_hour: n ?? NaN })} />
    </div>
    {value.enabled && !value.recipients.trim() && <p role="status" className="text-xs text-muted-foreground">
      {label('noRecipients')}
    </p>}
  </div>
})
